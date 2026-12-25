O OpenArc 0.6.1 mantém o vídeo à vista quando sai da janela, volta a executar extensões Manifest V2 e permite escolher uma edição no Windows e no Linux.

## Em todos os computadores

- Saia da janela durante a reprodução de um vídeo e este passa para Picture in Picture. Quando regressa, o vídeo volta ao respetivo separador. Uma opção em Avançado desativa este comportamento.
- O botão Voltar ao separador do Picture in Picture traz agora a janela do OpenArc para a frente.
- As extensões Manifest V2 continuam a funcionar, incluindo a versão completa do uBlock Origin.
- Os painéis laterais de extensões que mudam de separador para separador voltam a abrir, e os pop-ups que se fecham sozinhos desaparecem agora. As extensões fixadas e os botões da barra de ferramentas têm a mesma forma e o mesmo efeito ao passar o rato.
- Os agentes podem iniciar sessão com as credenciais do seu 1Password. Para as palavras-passe guardadas no OpenArc, confirma uma vez por dia para cada agente.
- Os separadores em segundo plano com gráficos 3D libertam a memória de vídeo.
- Os ícones dos sites mantêm-se na barra lateral depois de uma quebra de ligação.
- As letras com perna, como g e y, já não aparecem cortadas nas etiquetas e nos campos de texto.
- Revimos a interface em 46 idiomas, corrigimos termos errados e traduzimos o que ainda estava em inglês.

## Mac

- Utilize as chaves-passe do Porta-chaves iCloud e do 1Password através da janela do Google Chrome. O OpenArc apresenta primeiro a sua própria chave-passe. A opção está ativada quando o Google Chrome está instalado.
- Os Mac com processador Apple e os Mac Intel têm agora transferências separadas, cada uma com cerca de metade do tamanho. Continua disponível uma imagem de disco universal, e as atualizações escolhem a versão certa para o seu Mac.
- Instale com o Homebrew: `brew install levochkaa/tap/openarc`.

## Windows e Linux

- Escolha uma edição em Definições ▸ Geral. A predefinida tem apenas o motor do Chrome e é uma transferência mais pequena. A edição Completa acrescenta o Ladybird. Outras duas edições trazem apenas o Ladybird ou apenas a vista web do sistema.
- As instalações do Windows e do AppImage anteriores a esta versão continuam na edição Completa. O pacote `openarc` para apt e dnf já não inclui o Ladybird: instale `openarc-full` para o manter.

## Linux

- No Linux, também pode instalar o OpenArc com Flatpak, Nix ou o PKGBUILD do Arch.
- A importação encontra as novas pastas de perfil do Firefox e do LibreWolf no Linux.
