# 09: Catálogo e perfil

**What to build:** Um serviço de catálogo único guarda as capacidades e os perfis (`agent.md`). Quem abre uma sessão escolhe um perfil, e o perfil filtra o catálogo que o agente enxerga. Para usar as capacidades, o agente tem as meta-tools `search_tools` e `call_tool`, e a lista de tools enviada ao modelo é a mesma em qualquer perfil (ADR 0003).

**Blocked by:** 08 (Sessão com objetivo).

**Status:** ready-for-agent

- [ ] O serviço de catálogo, com capacidades (tools, skills, subagentes) e perfis (`agent.md`).
- [ ] Meta-tools `search_tools` e `call_tool` na lista fixa.
- [ ] A lista de tools enviada ao modelo é idêntica entre dois perfis diferentes (verificado em teste).
- [ ] O perfil declarado ao abrir a sessão filtra o que `search_tools` devolve.
- [ ] A definição achada entra como resultado, no fim do contexto.
- [ ] Testes do módulo Capacidades e do cliente do catálogo pela interface.
