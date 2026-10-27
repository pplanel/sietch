# 15: Failover

**What to build:** O Pedro mata o daemon principal e o primeiro proxy saudável da lista de prioridade assume, com o mandato seguinte. Os agentes livres, as sessões abertas, a fila de aprovações e os eventos agendados voltam. O turno que estava em curso recomeça sem refazer as tools interrompidas. Escritas do principal antigo são recusadas, e quando ele volta, volta como proxy (ADR 0008).

**Blocked by:** 05 (Storage de estado do runtime), 06 (Fila de aprovações), 08 (Sessão com objetivo), 12 (Eventos: tempo e fim de sessão), 14 (Proxy).

**Status:** ready-for-agent

- [ ] O principal renova um lease no storage de estado; os proxies leem o estado continuamente (espera quente).
- [ ] Lease expirado: o primeiro proxy saudável da lista configurada pelo Pedro o toma, com o mandato seguinte.
- [ ] O novo principal recupera os agentes livres, as sessões, a fila e os eventos.
- [ ] O turno interrompido recomeça sem refazer nenhuma tool interrompida.
- [ ] Um principal travado que escreve com o mandato velho é recusado (pela identidade, pelo histórico e pelo estado).
- [ ] O ex-principal volta como proxy.
- [ ] Testes do módulo Papel, mais um teste com dois daemons no mesmo processo dividindo um storage de estado em memória.
