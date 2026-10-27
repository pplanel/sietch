# A escrita da identidade é versionada e transacional

Toda mudança no self ou no diário vai primeiro para um buffer e é salva como próxima versão. Só depois é aplicada, por transação. Se a aplicação falhar, há rollback, a próxima versão continua salva e o caso vira erro operacional. O self nunca pode se corromper, o histórico evolutivo nunca pode se perder (sempre há rollback) e a próxima versão também não. A evolução do self é um processo separado das sessões (por exemplo, o dreaming); o desenho dele fica fora de escopo por ora.
