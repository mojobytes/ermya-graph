// SPDX-License-Identifier: MIT

use ermya_graph::gql::{
    AggFunc, BinOp, CallStatement, ConstReturnQuery, CreateClause, CreatePattern, DeleteClause,
    EdgeLength, Expr, GqlQuery, GqlValue, GroupByClause, ListPredKind, Literal, MatchClause,
    MergeClause, MutationClause, MutationStatement, OrderByClause, ParamRef, PipelineQuery,
    PipelineStage, PipelineTerminal, ReturnClause, ReturnItem, SetAssignment, SetClause,
    SkipClause, UnwindClause, WhereClause, WithClause,
    ffi_ast::{
        AstDirection, EdgePattern, LimitClause, NodePattern, OrderItem, PathPattern, UnaryOp,
        validate_node_labels,
    },
};

use ermya_graph::gql::{
    AccessLevelAst, AdminStatement, DatabaseOptions, DdlStatement, GrantTargetAst,
    SecretPlainPassword,
};

use crate::{Status, gql_values::MAX_DEPTH};

pub(crate) trait Ast: Sized {
    fn encode(&self) -> Result<GqlValue, Status> {
        self.encode_at(0)
    }

    fn encode_at(&self, depth: usize) -> Result<GqlValue, Status>;
    fn decode(value: GqlValue) -> Result<Self, Status>;
}

fn next_depth(depth: usize) -> Result<usize, Status> {
    if depth + 1 >= MAX_DEPTH {
        return Err(Status::GqlCompileError);
    }
    Ok(depth + 1)
}

fn fields<const N: usize>(value: GqlValue) -> Result<[GqlValue; N], Status> {
    let GqlValue::List(items) = value else {
        return Err(Status::InvalidArgument);
    };
    items.try_into().map_err(|_| Status::InvalidArgument)
}

fn variant(value: GqlValue) -> Result<(i64, GqlValue), Status> {
    let GqlValue::List(mut items) = value else {
        return Err(Status::InvalidArgument);
    };
    if items.is_empty() {
        return Err(Status::InvalidArgument);
    }
    let tag = i64::decode(items.remove(0))?;
    Ok((tag, GqlValue::List(items)))
}

macro_rules! scalar {
    ($type:ty, $variant:ident, $copy:expr) => {
        impl Ast for $type {
            fn encode_at(&self, _: usize) -> Result<GqlValue, Status> {
                Ok(GqlValue::$variant($copy(self)))
            }

            fn decode(value: GqlValue) -> Result<Self, Status> {
                match value {
                    GqlValue::$variant(value) => Ok(value),
                    _ => Err(Status::InvalidArgument),
                }
            }
        }
    };
}

scalar!(String, Str, Clone::clone);
scalar!(i64, Int, |value: &i64| *value);
scalar!(f64, Float, |value: &f64| *value);
scalar!(bool, Bool, |value: &bool| *value);

impl Ast for u32 {
    fn encode_at(&self, _: usize) -> Result<GqlValue, Status> {
        Ok(GqlValue::Int(i64::from(*self)))
    }

    fn decode(value: GqlValue) -> Result<Self, Status> {
        Self::try_from(i64::decode(value)?).map_err(|_| Status::InvalidArgument)
    }
}

impl Ast for u64 {
    fn encode_at(&self, _: usize) -> Result<GqlValue, Status> {
        Ok(GqlValue::Int(i64::from_ne_bytes(self.to_ne_bytes())))
    }

    fn decode(value: GqlValue) -> Result<Self, Status> {
        Ok(Self::from_ne_bytes(i64::decode(value)?.to_ne_bytes()))
    }
}

impl<T: Ast> Ast for Option<T> {
    fn encode_at(&self, depth: usize) -> Result<GqlValue, Status> {
        match self {
            Some(value) => value.encode_at(depth),
            None => Ok(GqlValue::Null),
        }
    }

    fn decode(value: GqlValue) -> Result<Self, Status> {
        match value {
            GqlValue::Null => Ok(None),
            other => T::decode(other).map(Some),
        }
    }
}

impl<T: Ast> Ast for Vec<T> {
    fn encode_at(&self, depth: usize) -> Result<GqlValue, Status> {
        let depth = next_depth(depth)?;
        self.iter()
            .map(|value| value.encode_at(depth))
            .collect::<Result<_, _>>()
            .map(GqlValue::List)
    }

    fn decode(value: GqlValue) -> Result<Self, Status> {
        let GqlValue::List(items) = value else {
            return Err(Status::InvalidArgument);
        };
        items.into_iter().map(T::decode).collect()
    }
}

impl<T: Ast> Ast for Box<T> {
    fn encode_at(&self, depth: usize) -> Result<GqlValue, Status> {
        self.as_ref().encode_at(depth)
    }

    fn decode(value: GqlValue) -> Result<Self, Status> {
        T::decode(value).map(Box::new)
    }
}

impl<A: Ast, B: Ast> Ast for (A, B) {
    fn encode_at(&self, depth: usize) -> Result<GqlValue, Status> {
        let depth = next_depth(depth)?;
        Ok(GqlValue::List(vec![
            self.0.encode_at(depth)?,
            self.1.encode_at(depth)?,
        ]))
    }

    fn decode(value: GqlValue) -> Result<Self, Status> {
        let [left, right] = fields(value)?;
        Ok((A::decode(left)?, B::decode(right)?))
    }
}

macro_rules! structure {
    ($name:ident { $($field:ident),* $(,)? }) => {
        impl Ast for $name {
            fn encode_at(&self, depth: usize) -> Result<GqlValue, Status> {
                let depth = next_depth(depth)?;
                Ok(GqlValue::List(vec![$(self.$field.encode_at(depth)?),*]))
            }

            fn decode(value: GqlValue) -> Result<Self, Status> {
                let [$($field),*] = fields(value)?;
                Ok(Self { $($field: Ast::decode($field)?),* })
            }
        }
    };
}

macro_rules! case_pattern {
    ($name:ident $variant:ident ( $($field:ident),* )) => { $name::$variant($($field),*) };
    ($name:ident $variant:ident { $($field:ident),* }) => { $name::$variant { $($field),* } };
    ($name:ident $variant:ident [ ]) => { $name::$variant };
}

macro_rules! case_decode {
    ($name:ident $variant:ident $value:expr, ( $($field:ident),* )) => {{
        let [$($field),*] = fields($value)?;
        Ok($name::$variant($(Ast::decode($field)?),*))
    }};
    ($name:ident $variant:ident $value:expr, { $($field:ident),* }) => {{
        let [$($field),*] = fields($value)?;
        Ok($name::$variant { $($field: Ast::decode($field)?),* })
    }};
    ($name:ident $variant:ident $value:expr, [ ]) => {{
        let [] = fields($value)?;
        Ok($name::$variant)
    }};
}

macro_rules! cases {
    ($name:ident { $($tag:literal => $variant:ident $fields:tt),* $(,)? }) => {
        impl Ast for $name {
            fn encode_at(&self, depth: usize) -> Result<GqlValue, Status> {
                let depth = next_depth(depth)?;
                match self {
                    $(case_pattern!($name $variant $fields) =>
                        encode_case!(depth, $tag, $fields)),*
                }
            }

            fn decode(value: GqlValue) -> Result<Self, Status> {
                let (tag, fields) = variant(value)?;
                match tag {
                    $($tag => case_decode!($name $variant fields, $fields)),*
                    , _ => Err(Status::InvalidArgument),
                }
            }
        }
    };
}

macro_rules! encode_case {
    ($depth:ident, $tag:expr, ( $($field:ident),* )) =>
        { Ok(GqlValue::List(vec![GqlValue::Int($tag), $($field.encode_at($depth)?),*])) };
    ($depth:ident, $tag:expr, { $($field:ident),* }) =>
        { Ok(GqlValue::List(vec![GqlValue::Int($tag), $($field.encode_at($depth)?),*])) };
    ($depth:ident, $tag:expr, [ ]) => { Ok(GqlValue::List(vec![GqlValue::Int($tag)])) };
}

macro_rules! codes {
    ($name:ident { $($tag:literal => $variant:ident),* $(,)? }) => {
        impl Ast for $name {
            fn encode_at(&self, _: usize) -> Result<GqlValue, Status> {
                Ok(GqlValue::Int(match self { $(Self::$variant => $tag),* }))
            }

            fn decode(value: GqlValue) -> Result<Self, Status> {
                match i64::decode(value)? {
                    $($tag => Ok(Self::$variant)),*
                    , _ => Err(Status::InvalidArgument),
                }
            }
        }
    };
}

codes!(BinOp {
    0 => Eq, 1 => NotEq, 2 => Lt, 3 => Gt, 4 => LtEq, 5 => GtEq, 6 => And, 7 => Or,
    8 => Add, 9 => Sub, 10 => Mul, 11 => Div, 12 => StartsWith, 13 => EndsWith,
    14 => Contains, 15 => In,
});
codes!(UnaryOp { 0 => Not, 1 => Neg });
codes!(AggFunc { 0 => Count, 1 => Sum, 2 => Avg, 3 => Min, 4 => Max, 5 => Collect });
codes!(ListPredKind { 0 => All, 1 => Any, 2 => None, 3 => Single });
codes!(AstDirection { 0 => Outgoing, 1 => Incoming, 2 => Both });

cases!(Expr {
    0 => Literal(value), 1 => Var(value), 2 => PropAccess { var, prop },
    3 => BinaryOp { left, op, right }, 4 => UnaryOp { op, expr },
    5 => IsNull { expr, negated }, 6 => Aggregate { func, arg }, 7 => FunctionCall { name, args },
    8 => ListPredicate { kind, var, list, predicate }, 9 => ShortestPath { pattern },
    10 => Subscript { list, index }, 11 => ListLit(items), 12 => ParamRef(value),
});
cases!(Literal {
    0 => Int(value), 1 => Float(value), 2 => Str(value), 3 => Bool(value), 4 => Null [], 5 => List(items),
});
cases!(ParamRef { 0 => Named(value), 1 => Positional(value) });
cases!(EdgeLength { 0 => Fixed [], 1 => Variable { min, max } });
cases!(MutationClause { 0 => Create(clause), 1 => Set(clause), 2 => Delete(clause), 3 => Merge(clause) });
cases!(CreatePattern {
    0 => Node { var, label, props, prop_map },
    1 => Edge { source_var, rel_label, rel_props, target_var },
});
cases!(SetAssignment {
    0 => Property { var, prop, value },
    1 => EntityOverwrite { var, map_expr },
    2 => EntityMerge { var, map_expr },
});
cases!(PipelineStage {
    0 => Match { clause, where_clause }, 1 => Unwind(clause), 2 => With(clause),
});
cases!(PipelineTerminal {
    0 => Return { clause, order_by, skip, limit }, 1 => Set(clause), 2 => Create(clause), 3 => Delete(clause),
});

structure!(GqlQuery {
    unwind_clause,
    match_clause,
    where_clause,
    return_clause,
    group_by,
    order_by,
    limit
});
structure!(MatchClause { patterns, path_var });
structure!(PathPattern { start, hops });
impl Ast for NodePattern {
    fn encode_at(&self, depth: usize) -> Result<GqlValue, Status> {
        let depth = next_depth(depth)?;
        Ok(GqlValue::List(vec![
            self.var.encode_at(depth)?,
            self.labels.encode_at(depth)?,
            self.props.encode_at(depth)?,
        ]))
    }

    fn decode(value: GqlValue) -> Result<Self, Status> {
        let [var, labels, props] = fields(value)?;
        let labels = Vec::<String>::decode(labels)?;
        validate_node_labels(&labels).map_err(crate::entities::entity_error)?;
        Ok(Self {
            var: Ast::decode(var)?,
            labels,
            props: Ast::decode(props)?,
        })
    }
}
structure!(EdgePattern {
    var,
    labels,
    props,
    direction,
    length
});
structure!(WhereClause { predicate });
structure!(ReturnClause { distinct, items });
structure!(ReturnItem { expr, alias });
structure!(GroupByClause { keys });
structure!(OrderByClause { items });
structure!(OrderItem { expr, ascending });
structure!(LimitClause { count });
structure!(SkipClause { count });
structure!(UnwindClause { expr, var });
structure!(ConstReturnQuery {
    items,
    distinct,
    limit,
    skip
});
structure!(MutationStatement {
    unwind_clause,
    match_clause,
    where_clause,
    mutation,
    set_clause,
    return_clause
});
structure!(CreateClause { patterns });
structure!(SetClause { assignments });
structure!(DeleteClause { detach, vars });
structure!(MergeClause {
    var,
    label,
    props,
    on_create,
    on_match,
    return_var
});
structure!(PipelineQuery { stages, terminal });
structure!(WithClause {
    distinct,
    items,
    where_clause,
    order_by,
    skip,
    limit
});
structure!(CallStatement {
    namespace,
    procedure,
    args,
    yield_col,
    unwind,
    return_clause
});

impl Ast for usize {
    fn encode_at(&self, depth: usize) -> Result<GqlValue, Status> {
        (*self as u64).encode_at(depth)
    }

    fn decode(value: GqlValue) -> Result<Self, Status> {
        Self::try_from(u64::decode(value)?).map_err(|_| Status::InvalidArgument)
    }
}

impl Ast for SecretPlainPassword {
    fn encode_at(&self, depth: usize) -> Result<GqlValue, Status> {
        next_depth(depth)?;
        Ok(GqlValue::List(
            self.as_bytes()
                .iter()
                .map(|byte| GqlValue::Int(i64::from(*byte)))
                .collect(),
        ))
    }

    fn decode(value: GqlValue) -> Result<Self, Status> {
        Vec::<i64>::decode(value)?
            .into_iter()
            .map(|code| u8::try_from(code).map_err(|_| Status::InvalidArgument))
            .collect::<Result<Vec<_>, _>>()
            .map(Self::new)
    }
}

codes!(AccessLevelAst { 0 => Read, 1 => ReadWrite });
cases!(GrantTargetAst { 0 => Named(name), 1 => Wildcard [] });
structure!(DatabaseOptions {
    max_size_bytes,
    max_connections
});

cases!(AdminStatement {
    0 => CreateUser { username, password },
    1 => DropUser { username },
    2 => AlterUserPassword { username, password },
    3 => AlterUserStatus { username, enabled },
    4 => AlterUserAdmin { username, is_admin },
    5 => ShowUsers [],
    6 => CreateDatabase { name, if_not_exists, options },
    7 => DropDatabase { name, if_exists },
    8 => ShowDatabases [],
    9 => Grant { username, target, level },
    10 => Revoke { username, target },
    11 => ShowGrants { filter_user },
});

cases!(DdlStatement {
    0 => CreateIndexLegacy { label, prop },
    1 => CreateIndexFor { label, prop },
    2 => DropIndex { label, prop },
    3 => CreateUniqueConstraint { label, prop },
    4 => DropConstraint { label, prop },
    5 => ShowIndexInfo [],
    6 => ShowConstraintInfo [],
    7 => SetLabelAppendOnly { label, on },
    8 => ShowAppendOnlyInfo [],
});
