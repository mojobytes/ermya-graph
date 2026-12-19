# Extension listener hook (0.14.1)

Hosts can pass `PaidStartupHooks::extension_listener` to
`start_server_with_registry`. The hook receives the server's `AuthProvider`,
`GraphRegistry` and shutdown receiver after those services have been built. It
binds its listener and returns `ExtensionListener` with the bound address and
task. A bind error aborts startup. `ServerReady::extension_addr` and
`ServerHandle::extension_addr` expose the resolved address when configured.

The extension task observes shutdown, stops accepting work and drains active
requests before returning. Server shutdown awaits it for at most
`shutdown_timeout_seconds`, then aborts the task and reports a timeout. The
server also observes an extension task that stops before shutdown and reports
its failure. If either listener fails, the server signals the shared shutdown
channel, waits for the other listener's bounded drain and closes the database
registry before returning the error.

The hook supplies access contracts, not an HTTP router or an authorization policy:
the extension's handler authenticates each request and checks database access
through the supplied registry.

The external example in
`crates/ermya-graph-index-example/tests/extension_listener_auth_test.rs`
starts an HTTP listener with this hook. Its test compares HTTP and Bolt access
for two users and two databases, and checks shutdown with an active request.
Run it with `cargo test -p ermya-graph-index-example --test
extension_listener_auth_test --features plain-tcp`. The example's database
access policy exists only in the test.
