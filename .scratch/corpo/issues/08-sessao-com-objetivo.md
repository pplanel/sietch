# 08: Sessão com objetivo

**What to build:** O Pedro, ou o agente livre, abre uma sessão por HTTP informando o agente, o objetivo e o projeto. Um mesmo agente pode ter várias sessões abertas ao mesmo tempo, todas guardadas no storage de estado. O agente propõe o fim e quem abriu a sessão confirma. Depois de cada turno, os resultados de tool que a resposta não usou são podados. O custo é somado por sessão e por agente, e o agente consegue reler o seu próprio raciocínio resumido. Ainda não há perfil (ele chega no ticket 09).

**Blocked by:** 02 (O agente é quem é), 04 (Ferramentas base sob guardrails), 05 (Storage de estado do runtime).

**Status:** ready-for-agent

- [ ] Abrir uma sessão (agente, objetivo, projeto), pelo Pedro via HTTP e pelo agente livre.
- [ ] Várias sessões concorrentes do mesmo agente; o estado delas fica no storage de estado.
- [ ] Listar as sessões abertas e o objetivo de cada uma.
- [ ] O agente propõe "objetivo cumprido"; a sessão só fecha quando quem abriu confirma.
- [ ] Os guardrails usam as regras do projeto da sessão.
- [ ] Poda depois de cada turno dos resultados de tool que a resposta não usou.
- [ ] Ledger de custo por sessão e por agente; raciocínio resumido consultável pelo próprio agente.
- [ ] Testes do módulo Agentes e sessões pela interface.
