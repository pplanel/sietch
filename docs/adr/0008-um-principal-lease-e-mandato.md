# Um principal por vez, com lease e mandato

Todo o runtime (agentes livres, sessões, loop, tools, guardrails, eventos, fila) roda num único daemon principal. Os outros daemons ficam como proxies do sistema local e em espera quente. O estado do runtime vive numa terceira camada de storage, separada da identidade e do histórico. O principal renova um lease nela e assina toda escrita com o seu mandato. Se o lease expirar, um proxy o toma com o mandato seguinte, e o storage passa a recusar escritas do mandato velho. Isso garante que um agente nunca escreva de dois lugares, mesmo quando um principal trava sem cair.

## Considered Options

- Rodar as sessões no proxy da máquina do projeto: recusado em favor de um único lugar de execução.
- Só lease, sem mandato: recusado, porque não protege contra um principal travado que continua escrevendo.
