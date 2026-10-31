# Changelog

All notable changes to this workspace will be documented in this file.

## [0.7.0] - 2026-10-31

### Features

- Enable corgi ([`b163058`](https://github.com/org/repo/commit/b1630580bc329deb1ae613297c1812ebf804244e))

## [0.6.0] - 2026-10-31

### Features

- **(dashboard)** Serve a dashboard page over HTTP ([`6f751f5`](https://github.com/org/repo/commit/6f751f595f910c080b4edfc7e7b60056eee042a3))

## [0.5.1] - 2026-10-30

### Bug Fixes

- Removing large dependency (duckdb embedded) ([`dff4bd3`](https://github.com/org/repo/commit/dff4bd3021c2cc0863a007b542a804447b238e46))
- Cargo lock updated ([`40a1691`](https://github.com/org/repo/commit/40a16917fbcf600412d756ce66cfd57313b1d3f9))
- Added duckdb library dependency ([`9f4faab`](https://github.com/org/repo/commit/9f4faabf128a1de7e41436dc2aa52c555fca9b6d))
- Ed ([`d581210`](https://github.com/org/repo/commit/d5812105093c99a2dbbf3a44ac0e5fb132f16b7e))

## [0.5.0] - 2026-10-28

### Features

- **(sietch_storage)** Add the StorageBackend primitive and its DuckDB backend ([`b08e2c6`](https://github.com/org/repo/commit/b08e2c62dfcd3cd0a255d0ec0f760c4875ee533e))
- **(sietch_storage)** Add the Valkey and NATS backends ([`c93f4a4`](https://github.com/org/repo/commit/c93f4a4301118d06cbbd2588aed5b16aae131b53))
- **(sietch_state)** The runtime state as an object in memory ([`24f4c92`](https://github.com/org/repo/commit/24f4c92965f750fd3cbbb57eab5cb02cd9d26fbb))
- **(sietch_guardrails)** Decide each action against a base of rules ([`be97035`](https://github.com/org/repo/commit/be970357b9265e2e02be448221e8b1337be4d8fa))
- **(sietch_model)** Tool use: tools offered, tool calls, results and replayed turns ([`01a5128`](https://github.com/org/repo/commit/01a5128d84a9c9c8f73a589f46cd968508b610ee))
- **(sietch_tools)** The six base tools over a machine's local system ([`cf4c756`](https://github.com/org/repo/commit/cf4c756b154d3e1cff32498aa5686759846051ce))
- **(sietch_agents)** The free agent uses the base tools under the guardrails ([`c7485d1`](https://github.com/org/repo/commit/c7485d17a8db56421f5e17dd4edeb8773b22954b))
- **(sietch_identity)** Versioned, transactional identity writes and the diary tools ([`8f42d35`](https://github.com/org/repo/commit/8f42d35cb07b097bdd5478792c755d5e7adc1083))
- **(sietch_approvals)** What only Pedro can decide waits in an approval queue ([`ae06904`](https://github.com/org/repo/commit/ae0690470e0528822e0bf32205f42a2c2e98a94a))
- **(sietch_daemon)** Single guardrails with a synced replica and project rules ([`28a0cef`](https://github.com/org/repo/commit/28a0cef51dfaf45e5a810a26bb50c045063bc427))
- **(sietch_agents)** Sessions with an objective, opened by Pedro or the free agent ([`ee16c97`](https://github.com/org/repo/commit/ee16c97a3a184caff5fe46ae833e3dd801d6b48b))

### Bug Fixes

- **(sietch_storage)** Stop swallowing errors when opening a NATS bucket ([`525688e`](https://github.com/org/repo/commit/525688ec2ae4d33ee82427efbb20b932b225d75e))
- **(sietch_tools)** Judge and run tools on where their paths really land ([`da4a376`](https://github.com/org/repo/commit/da4a376b5d4c049027f42c154c4b5655483e8aef))
- **(sietch_identity)** Keep versions safe across processes and imports re-runnable ([`9f7513d`](https://github.com/org/repo/commit/9f7513df71271f54d4d0867614a9c817b10613a1))
- **(sietch_approvals)** Apply the ticket 06 review findings ([`c0799c5`](https://github.com/org/repo/commit/c0799c54103820d4cfb22b63584715a279fad10d))
- **(sietch_guardrails)** Apply the ticket 07 review findings ([`e7a8a90`](https://github.com/org/repo/commit/e7a8a9078fb538080c978697a345e03f2e8dd8ef))

### Documentation

- **(design)** Note the open service interface, Proxy and ticket 05 decisions ([`860b91b`](https://github.com/org/repo/commit/860b91b5625383fcce75c5d48fed3433ca54d97c))
- **(ticket)** Split 05 into storage and state; mandate and role move to 14a ([`9b3d0f2`](https://github.com/org/repo/commit/9b3d0f2b26df1077b220755a91b4f915679163f0))
- **(ticket)** Close 05, storage and state ([`25bf032`](https://github.com/org/repo/commit/25bf032ca2ebf4b8ffc10768fbac112a908226df))
- **(ticket)** Close 04, base tools under guardrails ([`90da642`](https://github.com/org/repo/commit/90da642aba11942f56fb843e166616aefa03952e))
- **(ticket)** Close 08, session with an objective ([`1a07d72`](https://github.com/org/repo/commit/1a07d72ad9691a2e85b08712ec0b48d701a3dd1c))

### Revert

- Restore ticket 04, reverted by mistake ([`af25c95`](https://github.com/org/repo/commit/af25c95399a0384239d7efb73033fa031454bac0))

## [0.4.0] - 2026-10-27

### Features

- **(sietch_daemon)** Run the daemon as a runtime kernel with a Health service ([`8e8e704`](https://github.com/org/repo/commit/8e8e704ed0565ddc76dbf55458c868b74548414a))
- **(sietch_daemon)** Expose /query through a Chat service ([`8984273`](https://github.com/org/repo/commit/898427308f349a47e42685a61182f49ba1b96ebb))

### Refactoring

- **(sietch_daemon)** Services deliver endpoints and report to their supervisor ([`dee4880`](https://github.com/org/repo/commit/dee4880e0bf24217467cf11d72559f5af131e8fa))

### Documentation

- **(design)** Propose the lease service on NATS and the daemon core ([`1eda7f0`](https://github.com/org/repo/commit/1eda7f012942b3e760c610829fd4e8e7b2399918))
- **(design)** Settle mandate loss and treat role as a value ([`1b58d08`](https://github.com/org/repo/commit/1b58d08820c00b6f6c75e4b1723aa3d746e1453b))
- **(adr)** Drop the Portuguese twins ([`ad30249`](https://github.com/org/repo/commit/ad30249dc1e5185e58fb22d1549a3a26b55bd5c5))
- **(adr)** Accept the lease service and the daemon core ([`a2136a4`](https://github.com/org/repo/commit/a2136a4432acd4ca9bb096012d21fa2e9906fdb0))
- **(design)** Rework the daemon as a runtime kernel with registered services ([`ee408ce`](https://github.com/org/repo/commit/ee408ce4b7b20bf4852418a89351c82379d427a0))
- **(design)** Keep /query unloaded and make the services modules of the daemon ([`1d1d123`](https://github.com/org/repo/commit/1d1d123d4b377499fab5d0fba1526a388e04f2b2))
- **(design)** Make transports primitives, rename the follower role and LeaseD ([`164d322`](https://github.com/org/repo/commit/164d3221489770c7aa5b687b52d9a6ebf69d2967))
- **(adr)** Accept the daemon runtime kernel ([`6d8fd83`](https://github.com/org/repo/commit/6d8fd834e8411132e2e88bdbca202e36c186bb3a))
- **(glossary)** Runtime state is the state of every running service ([`38dcbbc`](https://github.com/org/repo/commit/38dcbbcfaada516f662f6111af217e3622b1510d))

## [0.3.0] - 2026-10-27

### Features

- **(identity)** Encrypt each agent's identity with its own key ([`8fa2143`](https://github.com/org/repo/commit/8fa21438d59c0a94a574f4ef1dc96e06c8c9856a))
- **(sietch)** Serve a chosen agent with its own identity ([`dfe7a4e`](https://github.com/org/repo/commit/dfe7a4e1d0089dc1c3567276845ca3dc1b6e40ec))

### Refactoring

- **(test_support)** Share the test fixtures across crates ([`b7921ff`](https://github.com/org/repo/commit/b7921ffcd74829c5beb6df21f98e3a7b4e8a5658))

## [0.2.3] - 2026-10-27

### Bug Fixes

- **(flake)** Pin the dependency build to a constant version ([`919748b`](https://github.com/org/repo/commit/919748b0754d1f260289fa5c67bef5e7640d06e0))
- **(flake)** Give clippy its own nightly dependency cache ([`7740ad4`](https://github.com/org/repo/commit/7740ad459ff63191be261a5c0b7c8516707e9313))

## [0.2.2] - 2026-10-27

### Bug Fixes

- Wrong bin ([`f169487`](https://github.com/org/repo/commit/f1694873fd2321c0b791a67fe5d7d9dd56c2e711))

## [0.2.1] - 2026-10-27

### Bug Fixes

- Flake default package ([`a2fc162`](https://github.com/org/repo/commit/a2fc1628715d6c40c1357bce5d56cd04e84b67d4))

## [0.2.0] - 2026-10-27

### Features

- **(sietch)** Free agent query, end to end ([`b86044f`](https://github.com/org/repo/commit/b86044f702b6855f018145495e4a79e4c1811bf7))

### Bug Fixes

- **(sietch)** Record an answer even if the client disconnects ([`9e4110e`](https://github.com/org/repo/commit/9e4110e0de530eef585ec51436c18584bc05bc0f))

### Refactoring

- **(sietch)** Authenticate API calls with a typed extractor ([`760b938`](https://github.com/org/repo/commit/760b938729842a2266d6dfd385b93ac6c8507144))
- **(sietch)** Read the bearer token as a typed header ([`3853670`](https://github.com/org/repo/commit/38536707fdbeabcc28b132dfa08636035fd0ea76))

## [0.1.1] - 2026-10-27

### Bug Fixes

- **(flake)** Nextest dont fail if there's no test in workspace ([`8d1248d`](https://github.com/org/repo/commit/8d1248db7a3e133dbe49c20a49fc3c753ddc1075))
- My-workspace-hack wrong version ([`b25ce0a`](https://github.com/org/repo/commit/b25ce0ae30ea9749e6b4843f9f919bc330f630b9))
- Cargo lock ([`db1e808`](https://github.com/org/repo/commit/db1e808188a843198d4d84ebd26f1914714627b5))

### Documentation

- Desenho: principal único, failover por lease e mandato, catálogo à parte, três storages ([`f634af7`](https://github.com/org/repo/commit/f634af7107f6b3d78ff99c67cb204d04d70348ce))
- Desenho: agent.md como perfil e subagente; failover sem repetir tools; prioridade fixa ([`b490ade`](https://github.com/org/repo/commit/b490adeb9c231393af050de61200e5ddeb8ab0f9))
- Spec do corpo v1 (ready-for-agent) ([`f462110`](https://github.com/org/repo/commit/f462110a9e61934a497db94a925ec86a1ed52580))
- Tickets do corpo v1 (01–16) ([`6e3e291`](https://github.com/org/repo/commit/6e3e291f8f71000b1b4ee462c5ffdc4db2a98063))
- All updated ([`c79324f`](https://github.com/org/repo/commit/c79324f851867db97f68b6aec8f45dbc324028f0))

## [0.1.0] - 2026-10-27

### Documentation

- Desenho do corpo: glossário, ADRs 0001-0007 e arquitetura com fluxos ([`429232a`](https://github.com/org/repo/commit/429232a453f96dd3ab1b4ba38aec40c4dd6ee7de))


