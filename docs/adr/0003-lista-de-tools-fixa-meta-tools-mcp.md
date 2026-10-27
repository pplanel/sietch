# A lista de tools enviada ao modelo é fixa

Na API da Anthropic o prefixo de cache segue a ordem tools → system → mensagens, e mudar qualquer definição de tool invalida tudo o que vem depois. Por isso a lista enviada ao modelo é fixa: as tools base mais duas meta-tools de um MCP, uma que busca no catálogo e outra que chama a capacidade escolhida. O catálogo (tools, skills e subagentes, filtrado pelo perfil da sessão) muda em runtime sem tocar no prefixo. Isso evita carregar tools diferentes por perfil, que daria um prefixo, e um cache, por perfil.
