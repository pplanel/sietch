# 03: Escrita na identidade que nunca se corrompe

**What to build:** O agente escreve no seu diário com uma tool assíncrona que roda fora do contexto da sessão. Entrada sem evidência não é gravada. Toda mudança no self ou no diário vai para um buffer, é salva como próxima versão e depois aplicada por transação. Se a aplicação falhar, há rollback, a próxima versão fica guardada e o caso vira erro operacional. O Pedro pode voltar o self para uma versão anterior, e o agente busca no seu diário sob demanda (ADR 0005).

**Blocked by:** 02 (O agente é quem é).

**Status:** ready-for-agent

- [ ] Tool de escrita no diário, assíncrona; o resultado não volta para a conversa.
- [ ] O gate de evidência recusa uma entrada sem evidência.
- [ ] Um único escritor por agente; escritas concorrentes são serializadas.
- [ ] Próxima versão, depois transação; se a transação falhar, rollback, próxima versão mantida e erro operacional registrado.
- [ ] O histórico evolutivo do self nunca é apagado; o rollback do self para uma versão escolhida funciona pela API.
- [ ] Busca no diário sob demanda; o que é achado entra no fim do contexto.
- [ ] Testes do módulo Identidade cobrindo falha na transação, concorrência e rollback.
