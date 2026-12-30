using Ermya.Graph;

using var graph = Graph.New();
graph.EnableMvcc();

using var create = GqlStatement.Compile("CREATE (:Plant {name: $name, capacity: $capacity})");
using var find = GqlStatement.Compile("MATCH (p:Plant) WHERE p.name = $name RETURN p.capacity AS capacity");

var parameters = new Dictionary<string, GqlValue>
{
    ["name"] = new GqlValue.Text("Planta A"),
    ["capacity"] = new GqlValue.Integer(42),
};

ulong transaction = graph.BeginTransaction();
graph.Execute(create, parameters, transaction);
if (graph.Execute(find, parameters).Rows.Count != 0)
    throw new InvalidOperationException("The graph exposed an uncommitted plant.");
graph.CommitTransaction(transaction);

GqlValue capacity = graph.Execute(find, parameters).Rows.Single()["capacity"];
if (capacity is not GqlValue.Integer(42))
    throw new InvalidOperationException("The committed query returned an unexpected capacity.");

Console.WriteLine("Planta A has capacity 42.");
