# Okamis Notas

Aplicativo desktop em Rust para preencher e emitir **notas fiscais comerciais em PDF** (documento comercial, **sem validade fiscal**), com interface gráfica escura em preto e azul.

O PDF gerado tem aparência de nota fiscal, mas **não é uma NF-e**: não substitui a nota fiscal eletrônica e não tem validade tributária. O projeto não integra SEFAZ, certificado digital, assinatura XML nem banco de dados.

## Requisitos

- Rust estável com Cargo (edição 2021; testado com `rustc`/`cargo` 1.100.1).
- Windows, Linux ou macOS com ambiente gráfico.
- Na primeira compilação é necessário acesso à internet para baixar as dependências (ou cache local do Cargo).

No Windows, se a compilação com a toolchain `*-pc-windows-gnu` reclamar de `dlltool`/`as`, instale o componente `rust-mingw` ou use a toolchain MSVC com o Visual Studio Build Tools:

```powershell
rustup component add rust-mingw
# ou
rustup default stable-msvc
```

Para embutir o ícone no executável, o `build.rs` usa `windres` (toolchain GNU) ou `rc.exe` (toolchain MSVC com Windows SDK). Se a ferramenta não estiver disponível, o build continua e mostra apenas um aviso; o `.exe` é gerado sem o ícone personalizado.

Na toolchain GNU, o `windres` não vem junto com o `rust-mingw`; instale o MinGW-w64/MSYS2 (no MSYS2, pacote `mingw-w64-x86_64-binutils`) e deixe o `windres.exe` no `PATH` para que o ícone seja embutido.

## Como rodar

Execute os comandos na raiz do projeto (o `assets/logo.png` e os arquivos gerados usam o diretório atual como referência):

```powershell
cargo run
```

Build de produção:

```powershell
cargo build --release
.\target\release\okamis-notas.exe
```

Testes:

```powershell
cargo test
```

## Funcionalidades

- Formulário com número (automático), série, data de emissão (`dd/mm/aaaa`) e alíquota do imposto (`%`).
- Campo de pagamento por boleto: aceita a linha digitável (47 dígitos) ou o código de barras (44 dígitos), valida os dígitos verificadores, mostra uma prévia e imprime o código de barras no PDF.
- Dados de emitente e destinatário: razão social, CNPJ e endereço.
- Tabela de itens editável: descrição, quantidade, valor unitário e total da linha, com botões para adicionar e remover itens.
- Rodapé fixo com subtotal, imposto e total sempre atualizados, além dos botões de ação e de uma faixa de status.
- Valores digitados em pt-BR (`1.234,56`, `10,5`); também é aceito ponto decimal quando não há vírgula (`1234.56`).
- Geração de PDF A4 em `nota_<numero>.pdf` no diretório atual, com numeração persistente.
- Salvamento e carregamento da nota em JSON por caixas de diálogo nativas.
- Validação dos campos antes de gerar o PDF, com mensagens de erro em português.
- Logo apenas com o símbolo (sem o texto “OkamisBudget”), usada na interface, na janela, no PDF e no ícone do executável.

## Como usar

1. Preencha os dados da nota e, se quiser, a alíquota do imposto em pontos percentuais (por exemplo, `10` para 10%).
2. Se a nota for paga por boleto, cole a linha digitável ou o código de barras no campo **Código de barras para pagamento (boleto)**.
3. Preencha os dados do emitente e do destinatário.
4. Preencha os itens; use **Adicionar item** e **Remover** conforme necessário.
5. Clique em **Gerar PDF**. Se houver algum campo inválido, a faixa de status mostra o primeiro erro encontrado.
6. Use **Salvar nota (JSON)** para guardar o rascunho e **Carregar nota** para reabri-lo depois.
7. Use **Nova nota** para limpar o formulário e iniciar a próxima nota com o próximo número disponível.

Gerar o PDF de uma nota já emitida sobrescreve `nota_<numero>.pdf`; a nota permanece na tela com o mesmo número até clicar em **Nova nota**.

### Número do documento

- O contador fica em `contador.json` (`{ "ultimo_numero": 1 }`), no diretório atual.
- Sem o arquivo, a primeira nota é a de número `1`.
- O contador só é gravado depois que o PDF é escrito com sucesso.
- Se o contador estiver corrompido ou ilegível, o aplicativo avisa na faixa de status e reinicia a numeração em `1`.
- Carregar um JSON com número maior eleva o próximo número em memória (o contador em disco só é atualizado ao gerar o PDF).
- Na interface e no PDF o número aparece com quatro dígitos (`Nº 0001`); o arquivo continua sendo `nota_1.pdf`.

### Imposto e arredondamento

- `aliquota_imposto` é um percentual em pontos percentuais: `10.0` significa 10%.
- `total da linha = arredondar(qtd × valor unitário, 2 casas)`
- `subtotal = arredondar(soma dos totais das linhas, 2 casas)`
- `imposto = arredondar(subtotal × alíquota / 100, 2 casas)`
- `total = arredondar(subtotal + imposto, 2 casas)`
- A interface arredonda quantidade para 3 casas, valor unitário e alíquota para 2 casas.

Assim, a soma dos totais exibidos nas linhas confere com o subtotal mostrado.

### Pagamento por boleto

- O campo **Código de barras para pagamento (boleto)** aceita:
  - a **linha digitável** com 47 dígitos, com ou sem pontos e espaços;
  - o **código de barras** com 44 dígitos.
- Ao digitar, o aplicativo valida os dígitos verificadores módulo 10 dos três campos e o dígito verificador geral módulo 11 do boleto. Se o código estiver inválido, a interface mostra o erro em vermelho e o botão **Gerar PDF** fica bloqueado pela validação.
- Quando o código é válido, a interface mostra o banco, o valor codificado no boleto (`valor aberto` quando é zero) e uma prévia do código de barras com a linha digitável formatada.
- No PDF, o bloco **PAGAMENTO** aparece na última página, à esquerda dos totais, com o código de barras Interleaved 2 of 5 (ITF) de 44 dígitos (módulo de 0,22 mm, 13 mm de altura e zona de silêncio) e a linha digitável impressa logo abaixo.
- O campo é opcional: se ficar vazio, o PDF não inclui o bloco de pagamento e continua mostrando o resumo com itens e quantidade total.
- O aplicativo **não gera boletos nem se comunica com bancos**: ele valida e imprime o código informado. O valor codificado no boleto não é comparado com o total da nota.
- Só há suporte a boletos bancários (44 ou 47 dígitos). Guias de arrecadação/convênio (48 dígitos) e PIX não são suportados.
- Código de exemplo para teste: `00190.50095 40144.816069 06809.350314 3 37370000000100` (código de barras correspondente: `00193373700000001000500940144816060680935031`).

## JSON da nota

O JSON usa a data no formato ISO (`aaaa-mm-dd`) e os nomes de campo do modelo:

```json
{
  "numero": 1,
  "serie": "1",
  "data_emissao": "2026-12-23",
  "emitente": {
    "razao_social": "Okamis Comércio Ltda.",
    "cnpj": "12.345.678/0001-99",
    "endereco": "Rua das Flores, 100, Centro, São Paulo/SP, 01000-000"
  },
  "destinatario": {
    "razao_social": "Cliente Exemplo S.A.",
    "cnpj": "98.765.432/0001-10",
    "endereco": "Avenida Principal, 200, Bairro Novo, Rio de Janeiro/RJ, 20000-000"
  },
  "itens": [
    {
      "descricao": "Notebook corporativo 14\" com 16 GB de RAM e SSD de 512 GB",
      "quantidade": 2.0,
      "valor_unitario": 4899.9
    }
  ],
  "aliquota_imposto": 10.0,
  "codigo_barras_pagamento": "00190.50095 40144.816069 06809.350314 3 37370000000100"
}
```

- O rascunho pode ser salvo mesmo incompleto; a validação só acontece em **Gerar PDF**.
- O nome sugerido é `nota_<numero>.json`; se você omitir a extensão ao salvar, o aplicativo acrescenta `.json`.
- Um JSON estruturalmente inválido é recusado com uma mensagem de erro.
- O campo `codigo_barras_pagamento` é opcional: JSONs antigos sem esse campo continuam sendo carregados, com o campo vazio.

## PDF gerado

- Papel A4, margens de 15 mm, fontes Helvetica padrão.
- Cabeçalho preto com faixa azul, logo, título, série, data e número.
- Cartões de emitente e destinatário.
- Tabela de itens com descrições quebradas em várias linhas; com muitos itens, o documento continua nas páginas seguintes com cabeçalho de continuação e repete o rodapé.
- Na última página: bloco de totais e, à esquerda, o bloco de pagamento com código de barras e linha digitável (quando há boleto informado) ou o resumo com itens e quantidade total.
- Rodapé em todas as páginas com `Documento sem validade fiscal`, número/série e `Página X de Y`.
- A logo é lida de `assets/logo.png` a cada geração e embutida sem perdas (Flate). Se estiver ausente ou inválida, o PDF usa uma identificação azul de reserva com `OK` e o status avisa.

## Logo e ícone do executável

- **`assets/logo.png`** é a fonte da logo: tem 600 × 600 px, fundo escuro e apenas o símbolo amarelo, sem o nome “OkamisBudget”. É usada na interface, no ícone da janela e no PDF.
- **`assets/logo.ico`** contém o mesmo símbolo em 16, 24, 32, 48, 64, 128 e 256 px. O `build.rs` embute esse ícone (e informações de versão) no `.exe` durante a compilação.
- Para trocar a logo:
  1. Substitua `assets/logo.png` por outro PNG (prefira fundo escuro ou transparente e pelo menos 300 px no maior lado).
  2. Gere novamente o ícone do executável (opcional se você não se importa com o ícone antigo no Explorer):

     ```powershell
     powershell -ExecutionPolicy Bypass -File .\scripts\gerar_icone.ps1
     ```

  3. Reinicie o aplicativo para atualizar interface, janela e PDF. Para atualizar o ícone gravado no `.exe`, rode `cargo build` (ou `cargo build --release`) novamente.
- Detalhes de exibição: na interface a logo fica centralizada no topo com altura de 78 px (largura limitada a 140 px); no PDF é ajustada proporcionalmente dentro de uma área de 33 mm no cabeçalho principal e 13 mm no cabeçalho de continuação.
- Se `assets/logo.png` não existir, a interface mostra um bloco azul com “OK” e a mensagem `Logo não encontrada em assets/logo.png • usando a identificação padrão`, e o PDF usa a identificação de reserva. Sem `assets/logo.ico` (ou sem `windres`/`rc.exe`), o build avisa e gera o executável sem o ícone personalizado.

## Estrutura do projeto

```text
OkamisNyF/
├── assets/
│   ├── logo.png          # logo usada na GUI, no ícone da janela e no PDF
│   └── logo.ico          # ícone do executável gerado a partir da logo.png
├── scripts/
│   └── gerar_icone.ps1   # recria o logo.ico a partir do logo.png
├── src/
│   ├── main.rs           # inicialização do eframe e ícone da janela
│   ├── app.rs            # interface egui, ações e persistência pela GUI
│   ├── boleto.rs         # leitura/validação do boleto e codificação ITF
│   ├── model.rs          # estruturas, cálculos, validação, JSON e contador
│   ├── pdf.rs            # geração e layout do PDF com printpdf
│   └── theme.rs          # paleta preta/azul, estilos e botões
├── build.rs              # embute ícone e versão no executável do Windows
├── Cargo.toml
├── Cargo.lock
├── .gitignore
└── README.md
```

## Dependências principais

- `eframe` / `egui` 0.38.1 — interface gráfica.
- `printpdf` 0.14.0 (feature `png`) — geração do PDF.
- `image` 0.25.10 (feature `png`) — leitura da logo.
- `serde` / `serde_json` — persistência em JSON.
- `chrono` 0.4.46 — datas.
- `rfd` 0.18.0 — diálogos nativos de abrir e salvar.
- O `build.rs` não usa crates extras: chama `windres` ou `rc.exe` diretamente.

## Testes

`cargo test` cobre 35 casos, entre eles:

- cálculo de subtotal, imposto e total, incluindo arredondamento e alíquota zero;
- validação de campos obrigatórios, itens, alíquota e código de pagamento;
- ida e volta de JSON, JSON antigo sem o campo de pagamento e persistência do contador;
- formatação e leitura de moeda, quantidade, percentual e data em pt-BR;
- conversão entre linha digitável e código de barras do boleto, dígitos verificadores módulo 10/11 e rejeição de códigos inválidos;
- codificação Interleaved 2 of 5 (ITF), incluindo o total de 405 módulos de um boleto;
- geração de PDF de uma e de várias páginas, com e sem código de barras;
- logo PNG embutida, logo inválida e fallback;
- sanitização de caracteres e quebra de texto.

## Limitações

- Documento comercial sem validade fiscal; não é NF-e.
- Sem integração com SEFAZ, certificado digital, assinatura XML ou banco de dados.
- O código de pagamento é apenas validado e impresso; o aplicativo não gera boletos, não registra pagamentos e não confere se o valor do boleto é igual ao total da nota.
- O layout do PDF usa as fontes padrão Helvetica (WinAnsi); caracteres fora dessa codificação, como emojis, são substituídos por `?` no PDF. Na interface eles continuam sendo exibidos normalmente.
