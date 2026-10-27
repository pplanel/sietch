# 16: Busca no histórico

**What to build:** O agente livre acha o que qualquer agente fez em qualquer sessão. Para isso usa uma capacidade de busca do catálogo, apoiada no `HistoryReader`. O contexto recebe só o que a busca achou.

**Blocked by:** 09 (Catálogo e perfil).

**Status:** ready-for-agent

- [ ] Trait `HistoryReader`, com um adaptador para o log local e um para o ghola.
- [ ] Uma capacidade de busca no histórico registrada no catálogo.
- [ ] O agente livre busca em sessões de todos os agentes; o diário de outro agente nunca aparece.
- [ ] Os resultados entram no fim do contexto.
- [ ] Testes do módulo Histórico (leitura) pela interface.
