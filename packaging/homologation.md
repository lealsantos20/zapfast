# Homologação do fork Konexar

## CI regular

Os PRs com alterações de código e os pushes para `main` executam os testes
Rust no Windows x64 e Linux x64, além de formatação, Clippy, documentação Rust,
auditoria de dependências e verificações de política. O CI mantém os testes
com as funcionalidades padrão e com todas as funcionalidades. Não executa
macOS, ARM64, Nix ou a compilação adicional Debian 12 no ciclo regular.

O código e as receitas de empacotamento originais continuam no repositório.
Workflows herdados de publicação e manutenção são reservados ao repositório
original, incluindo release, empacotamento, Flatpak, documentação e triagem.

## Gerar executáveis de teste

1. No repositório `lealsantos20/zapfast`, abra **Actions > Homologation x64**.
2. Escolha **Run workflow**, selecione a branch a homologar e a plataforma:
   `windows` (padrão), `linux` ou `both`.
3. Aguarde o build e baixe o artefato na página da execução. Os arquivos
   ficam disponíveis por 14 dias. Cada build inclui a licença MIT, avisos
   de terceiros e hashes SHA-256.

### Windows

Extraia o ZIP do artefato em uma pasta de teste. Para experimentar a interface
sem vincular um WhatsApp real, abra o PowerShell na pasta e execute:

```powershell
.\zapfast.exe --demo
```

O executável de homologação não é assinado digitalmente. A primeira versão
entrega somente o ZIP; o MSI terá uma identidade de instalação própria antes
de ser distribuído, para não substituir uma instalação original.

### Linux

Extraia primeiro o ZIP do artefato e depois `zapfast-linux-x64.tar.gz`.
O binário é compilado em Debian 12 para manter a compatibilidade de release
já usada pelo projeto. Instale as bibliotecas de execução de áudio, OpenGL
e da interface gráfica que a sua distribuição exige. Teste com:

```sh
cd zapfast-linux-x64
./zapfast --demo
```

Os formatos DEB e AppImage serão preparados na etapa de distribuição.

## Segurança e publicação

Os artefatos são builds de homologação, não releases. O modo demo usa dados
sintéticos. Fora do modo demo, o fork ainda compartilha a identidade local
do ZapFast original; não execute os dois ao mesmo tempo e faça backup antes
de testar com dados reais. O cliente não é oficial do WhatsApp.

O canal de consulta de atualizações aponta para `lealsantos20/zapfast`;
a verificação de assinatura não foi relaxada. Antes de disponibilizar um
release próprio, configure chaves de atualização independentes, identidade
de instalação e diretórios de dados do fork, assinatura e um workflow de
publicação revisado. Não reutilize os segredos nem as credenciais de publicação
do projeto original. Nenhuma release é publicada automaticamente pelo workflow
de homologação.
