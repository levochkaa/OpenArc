O OpenArc 0.6.1 mantém o vídeo à vista quando você sai da janela, volta a executar extensões Manifest V2 e permite escolher uma edição no Windows e no Linux.

## Em todos os computadores

- Saia da janela durante a reprodução de um vídeo e ele passa para o Picture in Picture. Quando você volta, ele retorna à guia de origem. Uma opção em Avançado desativa isso.
- O botão Voltar à guia do Picture in Picture agora traz a janela do OpenArc para a frente.
- As extensões Manifest V2 continuam funcionando, inclusive a versão completa do uBlock Origin.
- Os painéis laterais de extensões que mudam de uma guia para outra voltaram a abrir, e os pop-ups que se fecham sozinhos agora somem. As extensões fixadas e os botões da barra de ferramentas têm o mesmo formato e o mesmo efeito ao passar o mouse.
- Os agentes podem fazer login com as credenciais do seu 1Password. Para as senhas salvas no OpenArc, você confirma uma vez por dia para cada agente.
- As guias em segundo plano com gráficos 3D liberam a memória de vídeo.
- Os ícones dos sites continuam na barra lateral depois de uma queda de conexão.
- As letras com perna, como g e y, não aparecem mais cortadas em rótulos e campos de texto.
- Revisamos a interface em 46 idiomas, corrigimos termos errados e traduzimos o que ainda estava em inglês.

## Mac

- Use as chaves-senha das Chaves do iCloud e do 1Password pela janela do Google Chrome. O OpenArc oferece primeiro a própria chave-senha. A opção fica ativada quando o Google Chrome está instalado.
- Apple Silicon e Intel agora têm downloads separados, cada um com cerca de metade do tamanho. Uma imagem de disco universal continua disponível, e as atualizações escolhem a versão certa para o seu Mac.
- Instale com o Homebrew: `brew install levochkaa/tap/openarc`.

## Windows e Linux

- Escolha uma edição em Configurações ▸ Geral. A padrão tem só o mecanismo do Chrome e é um download menor. A edição Completa adiciona o Ladybird. Outras duas edições trazem só o Ladybird ou só a visualização web do sistema.
- As instalações do Windows e do AppImage anteriores a esta versão continuam na edição Completa. O pacote `openarc` para apt e dnf não inclui mais o Ladybird: instale `openarc-full` para mantê-lo.

## Linux

- No Linux, você também pode instalar o OpenArc com Flatpak, Nix ou o PKGBUILD do Arch.
- A importação encontra as novas pastas de perfil do Firefox e do LibreWolf no Linux.
