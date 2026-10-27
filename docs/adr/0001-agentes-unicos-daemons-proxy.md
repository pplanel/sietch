# Agentes únicos; outros daemons são proxies

Liet, Duncan e Thufir existem num só lugar por vez e nunca são duplicados. Podem existir vários daemons, mas um daemon numa máquina onde o agente não está é um proxy: dá acesso àquela máquina e não hospeda uma cópia do agente. Um agente pode migrar de um daemon para outro, mas o runtime e a evolução do self e da memória são atômicos. A alternativa óbvia, uma cópia do agente em cada máquina como no Claude Code de hoje, foi recusada porque divide a identidade.
