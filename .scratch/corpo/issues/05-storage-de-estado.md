# 05: Storage de estado do runtime

**What to build:** A terceira camada de storage, separada da identidade e do histórico, onde vive o estado do runtime (ADR 0008). O daemon grava nela o seu papel e o seu mandato. Toda escrita leva o mandato, e o storage recusa escrita com mandato velho. O Pedro vê o papel e o mandato pela API, e eles sobrevivem a um reinício do daemon.

**Blocked by:** 01 (Consulta ao agente livre).

**Status:** ready-for-agent

- [ ] Trait do storage de estado, com um adaptador local e um em memória.
- [ ] Toda escrita leva o mandato; uma escrita com mandato menor que o atual é recusada.
- [ ] O daemon grava o seu papel (principal) e o seu mandato.
- [ ] Um endpoint HTTP mostra papel e mandato.
- [ ] Reiniciar o daemon preserva o que está no storage de estado.
- [ ] Testes do storage de estado pela interface, incluindo a recusa por mandato velho.
