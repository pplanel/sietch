# 01: Consulta ao agente livre, ponta a ponta

**What to build:** O Pedro sobe um daemon do corpo, num repo novo sobre o `rig` (o `in_a_diet` serve só de referência, ADR 0007), e faz uma consulta HTTP autenticada. A resposta volta em stream, vinda do modelo. Cada consulta é gravada no log local do histórico, e cada chamada ao modelo registra tokens, cache e custo, além do raciocínio resumido. Ainda sem identidade e sem ferramentas.

**Blocked by:** None (can start immediately).

**Status:** ready-for-agent

- [ ] Repo novo criado, com o `rig` como biblioteca, clippy pedantic e `unsafe_code` proibido.
- [ ] O daemon sobe e atende HTTP.
- [ ] Trait `Auth`, com adaptador de token e um em memória; chamada sem autenticação é recusada.
- [ ] Trait `ModelProvider`, com adaptador Anthropic e um fake roteirizado para os testes.
- [ ] A resposta à consulta vem em stream.
- [ ] Trait `HistoryWriter`, com o log local como adaptador padrão; consulta e resposta são gravadas.
- [ ] Observabilidade: por chamada, tokens de entrada e saída, leitura e escrita de cache, custo e raciocínio resumido, tudo gravado.
- [ ] Testes por módulo, pela interface de cada um (API, Auth, Modelo, Histórico, Observabilidade), com adaptadores em memória.
