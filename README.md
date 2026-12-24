# Okamis Notas

Aplicativo desktop em Rust (egui/eframe, tema preto e azul) para:

- gerar **nota fiscal comercial em PDF** (documento auxiliar **sem validade fiscal**);
- emitir **NF-e (modelo 55)** e **NFC-e (modelo 65)** de verdade na SEFAZ, com certificado digital A1, XML 4.00 assinado (XMLDSig), QR Code da NFC-e, protocolo de autorização e DANFE em PDF.

> Importante: o PDF comercial não é NF-e. A emissão fiscal só acontece nos botões do painel **Emissão fiscal (SEFAZ)**, usando o certificado do emitente e os dados fiscais reais configurados. Por padrão o app opera em **HOMOLOGAÇÃO** (sem valor fiscal); **PRODUÇÃO** exige confirmação explícita na tela.

## Requisitos

- Rust estável com Cargo (edição 2021; testado com `rustc`/`cargo` 1.100.1).
- Windows, Linux ou macOS com ambiente gráfico.
- Certificado digital A1 (`.pfx`/`.p12`) do emitente: e-CNPJ para emitente CNPJ ou e-CPF para emitente CPF.
- Acesso HTTPS à SEFAZ da UF do emitente.
- Na primeira compilação é necessário acesso à internet para baixar as dependências (ou cache local do Cargo).

No Windows, se a compilação com a toolchain `*-pc-windows-gnu` reclamar de `dlltool`/`as`, instale o componente `rust-mingw` ou use a toolchain MSVC com o Visual Studio Build Tools. Para o ícone do `.exe`, o `build.rs` usa `windres` (GNU) ou `rc.exe` (MSVC); sem a ferramenta o build continua e avisa.

O TLS mútuo usa `native-tls` (no Windows, Schannel) — não é necessário `gcc`/`ring` para compilar.

## Como rodar

Execute na raiz do projeto (`assets/logo.png` e os arquivos gerados usam o diretório atual):

```powershell
cargo run
cargo test --offline
cargo clippy --all-targets --offline -- -D warnings
cargo build --release --offline
.\target\release\okamis-notas.exe
```

## Funcionalidades

### Documento comercial (PDF sem validade fiscal)

- Formulário com número (automático), série, data de emissão (`dd/mm/aaaa`) e alíquota do imposto (`%`).
- Campo de pagamento por boleto: aceita linha digitável (47 dígitos) ou código de barras (44 dígitos), valida os DVs, mostra prévia e imprime o código ITF no PDF.
- Emitente/destinatário comerciais (razão social, CNPJ, endereço), tabela de itens editável e rodapé com totais.
- Valores em pt-BR (`1.234,56`, `10,5`); também aceita ponto decimal sem vírgula.
- PDF A4 em `nota_<numero>.pdf` no diretório atual, contador em `contador.json`.
- Salvar/carregar rascunho em JSON, validação com mensagens em português e logo apenas com o símbolo.

### Emissão fiscal (SEFAZ)

- **Modelos**: NF-e (55) e NFC-e (65), ambiente HOMOLOGAÇÃO (padrão) ou PRODUÇÃO (com confirmação explícita).
- **Emitente tipado**: `Emitente::Cnpj` (CNPJ 14 dígitos, IE, CRT, série 000–889) ou `Emitente::Cpf` (CPF 11 dígitos, IE vinculada ao CPF, certificado e-CPF, série 920–969 em software próprio para NF-e; NT 2018.001 / NT 2023.002). A NFF (tpEmis=3, sem série reservada e com assinatura SVRS) não é suportada.
- **Destinatário tipado**: CNPJ ou CPF (DVs validados), `<indIEDest>` 1/2/9, ou NFC-e sem documento (`<dest>` omitido) somente com opção explícita e se a UF permitir. CPF usa `indIEDest=9`. Nunca confunde `<dest>` com `<emit>`.
- **Chave de acesso**: CPF do emitente preenchido com zeros à esquerda até 14 posições (ex.: `52998224725` → `00052998224725`).
- **Certificado ↔ emitente**: e-CNPJ confere com CNPJ; e-CPF confere com CPF; validade do certificado é checada e avisos de vencimento próximo aparecem na tela.
- **XML 4.00 + XMLDSig**: assinatura RSA-SHA1 com C14N do `<infNFe>` via `fiscal-crypto` (puro Rust, exigido pelo schema). SHA-256 não é usado (gera rejeição 225).
- **Layout vigente**: por padrão **PL_010 (NT 2025.002 — IBS/CBS/IS/IBSCBSTot)**, com CST de IBS/CBS, cClassTrib e alíquotas; opção de desmarcar para PL_009 legado somente se a UF aceitar.
- **Serviços SOAP 1.2 com TLS mútuo**: `nfeStatusServico`, `nfeAutorizacao` (lote síncrono de 1 nota, `indSinc=1`), `nfeRetAutorizacao` (recibo `nRec`), `nfeConsultaProtocolo` e `nfeInutilizacao`. URLs por UF/modelo/ambiente vêm de `fiscal-sefaz`.
- **NFC-e**: QR Code versão 2 (padrão, com CSC) ou versão 3 (NT 2025.001, apenas online); contingência offline (`tpEmis=9`) com QR v2 e envio posterior pelo botão **Transmitir pendente**; rejeição 781 tratada como rejeição (não há denegação para NFC-e); DANFE NFC-e com QR Code.
- **Respostas**: `cStat`, `xMotivo`, `nRec`, `nProt` e chave são exibidos; rejeições 126, 225, 401, 495, 560 e 781 têm explicação em português.
- **Persistência**: XML assinado (`{chave}-nfe.xml`), protocolo (`{chave}-protNFe.xml`), XML autorizado (`{chave}-procNFe.xml`), inutilização (`{procInutNFe}`) e DANFE (`danfe_{chave}.pdf`) em `documentos_fiscais/`.
- **DANFE** em PDF A4 com faixa preta/azul, logo, avisos (HOMOLOGAÇÃO/SEM VALOR FISCAL, contingência offline, não autorizado), chave de acesso, QR Code (NFC-e), emitente, destinatário, itens paginados, totais, protocolo e rodapé.
- **Inutilização de faixa** (`nNFIni`–`nNFFin`) assinada com o certificado do emitente e persistida quando homologada.

### Segurança

- Certificado `.pfx/.p12` e senha **nunca** ficam no código ou no repositório.
- A senha do certificado é digitada em campo mascarado e vale só para a sessão; também pode vir da variável de ambiente indicada (padrão `OKAMIS_CERT_SENHA`) ou de um arquivo `.env` local. Prioridade: campo da UI → variável de ambiente → `.env`.
- O token CSC da NFC-e **não é gravado no JSON** da nota (precisa ser informado a cada sessão).
- Nenhum certificado, chave privada ou senha é impresso em logs ou mensagens de erro.
- `.gitignore` bloqueia `*.pfx`, `*.p12`, `*.key`, `.env`, `documentos_fiscais/`, `config_fiscal*` e `nota_*.json`.

Exemplo de `.env` local (não versionado):

```dotenv
OKAMIS_CERT_SENHA=sua-senha-aqui
```

## Emissão fiscal: passo a passo

1. Em **Emissão fiscal (SEFAZ)**, escolha ambiente e modelo. O app inicia em **Homologação**. Para **Produção**, é obrigatório marcar a confirmação explícita.
2. Escolha **Pessoa jurídica (CNPJ)** ou **Pessoa física (CPF)** e preencha documento, razão social, IE, CRT/regime e endereço completo (UF, município com código IBGE e CEP).
3. Escolha o destinatário: CNPJ, CPF ou Sem documento (só NFC-e, marcando a opção de permitir). Preencha IE/indICMS conforme o caso.
4. Preencha os parâmetros fiscais: série, natureza da operação, CFOP, NCM, unidade, CSOSN/CST, alíquota de ICMS, CST de PIS/COFINS e forma de pagamento (`tPag`).
5. Para NFC-e, informe CSC (id e token) e versão do QR (v2 padrão; v3 somente online). Para contingência offline, marque a opção e informe a justificativa (15–256 caracteres).
6. Informe o caminho do certificado A1 e a senha (ou use env/`.env`).
7. Clique em **Emitir / gerar XML**. Em contingência offline, o XML é gerado e salvo sem transmissão; use **Transmitir pendente** depois. Em homologação normal, o XML é assinado, salvo e enviado em lote síncrono.
8. Consulte o resultado (`cStat`, `xMotivo`, `nRec`, `nProt`). Se o lote for assíncrono, use **Consultar recibo**; se necessário, **Consultar protocolo** pela chave; **Status SEFAZ** verifica `nfeStatusServico`.
9. Clique em **Gerar DANFE** para gerar o PDF em `documentos_fiscais/` (com aviso de homologação e mensagem de não autorizado se ainda não houver protocolo válido) e em **Salvar XML...** para exportar o `nfeProc`.
10. **Inutilizar faixa** envia a faixa de numeração informada com justificativa (15–255 caracteres).

### Exemplos de `<emit>` e chave de acesso (homologação)

Emitente CNPJ:

```xml
<emit>
  <CNPJ>11222333000181</CNPJ>
  <xNome>Okamis Comercio Ltda</xNome>
  <enderEmit>...</enderEmit>
  <IE>1234567890</IE>
  <CRT>1</CRT>
</emit>
```

Emitente CPF (série 920–969):

```xml
<emit>
  <CPF>52998224725</CPF>
  <xNome>Produtor Rural Exemplo</xNome>
  <enderEmit>...</enderEmit>
  <IE>9876543210</IE>
  <CRT>3</CRT>
</emit>
```

A chave de acesso (44 dígitos) usa o CPF alinhado à direita em 14 posições:
`cUF(2) AAMM(4) 00052998224725(14) mod(2) serie(3) nNF(9) tpEmis(1) cNF(8) cDV(1)`.
Para emitente CNPJ, as 14 posições trazem o CNPJ: `11222333000181`. Em homologação, `tpEmis=1` (normal) ou `9` (offline); `tpAmb=2`.

### Exemplos de `<dest>`

Destinatário CNPJ (contribuinte):

```xml
<dest>
  <CNPJ>45997418000153</CNPJ>
  <xNome>Empresa Destino Ltda</xNome>
  <enderDest>...</enderDest>
  <indIEDest>1</indIEDest>
  <IE>1234567890</IE>
  <email>destino@exemplo.com.br</email>
</dest>
```

Destinatário CPF (sempre não contribuinte):

```xml
<dest>
  <CPF>52998224725</CPF>
  <xNome>Maria Exemplo</xNome>
  <enderDest>...</enderDest>
  <indIEDest>9</indIEDest>
</dest>
```

Na NFC-e o `<enderDest>` é omitido; sem documento, o grupo `<dest>` não é gerado (apenas com `permitir_sem_documento` e se a UF aceitar).

## JSON da nota

O JSON continua com o formato comercial e ganhou o bloco opcional `fiscal` (sem senha, sem CSC token):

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
  "codigo_barras_pagamento": "00190.50095 40144.816069 06809.350314 3 37370000000100",
  "fiscal": {
    "modelo": "Nfe",
    "ambiente": "Homologacao",
    "serie": 1,
    "usar_pl010": true
  }
}
```

Campos ausentes em JSONs antigos são preenchidos com os padrões (`#[serde(default)]`). O nome sugerido é `nota_<numero>.json`.

## Relatório de otimização

Medição em release no Windows, mesma máquina:

| Métrica | Antes (baseline) | Depois |
|---|---:|---:|
| `target/release/okamis-notas.exe` | 45.715.350 bytes (45,72 MB / 43,60 MiB) | 6.392.832 bytes (6,39 MB / 6,10 MiB) |
| Crates únicos em `cargo tree` | 235 | 237 (49 removidos, 51 adicionados pela stack fiscal/glow) |
| Testes | 35 | 72 |

- **Redução do binário**: ~39,32 MB (-86%), mesmo com toda a stack fiscal nova, graças a `[profile.release]` (`opt-level = "z"`, `lto = true`, `codegen-units = 1`, `panic = "abort"`, `strip = true`), `eframe` sem `wgpu` (apenas `glow`, `default_fonts`, `clipboard`), `printpdf` só com `png`, `qrcode` sem `image` e remoção de dependências não usadas (ex.: `anyhow`).
- **Crates removidos do baseline**: 49 (pilha `wgpu`/`naga`/`vello`, `webbrowser`, `sys-locale`, `unicode-width` etc., substituída por `glow`/`glutin`).
- **Crates adicionados**: 51, quase todos da stack fiscal (`fiscal-core`, `fiscal-crypto`, `fiscal-sefaz`, `ureq`, `native-tls`, `schannel`, `qrcode`, criptografia PKCS#12/RSA/XML).
- **Comandos**: `cargo tree --offline` e `cargo tree --offline -e features` foram gerados (listas completas em cache local). `cargo bloat --release` não está instalado neste ambiente (`no such command: bloat`), portanto não foi executado; pode ser instalado com `cargo install cargo-bloat` e rodado com `cargo bloat --release --crates`.
- **Qualidade**: `cargo clippy --all-targets --offline -- -D warnings` sem avisos e `cargo test --offline` com 72 testes passando.

### Alternativas leves avaliadas

- **PDF**: `printpdf 0.14` com apenas `png` foi mantido (já leve, puro Rust, sem dependência de sistema). Alternativas como `lopdf` puro exigiriam reimplementar layout/fontes; `wkhtmltopdf`/`chromium` aumentariam muito o tamanho e exigiriam binário externo.
- **HTTP/TLS**: `ureq 2.12` (`native-tls`) em vez de `reqwest`/`rustls` — evita `ring`/`gcc` no Windows e reduz binário; `reqwest` traria Tokio/hyper. O custo é manter o envelope SOAP 1.2 e o mTLS em `src/sefaz.rs`.
- **UI**: `eframe` com `glow` (e não `wgpu`) reduz dezenas de crates e ~vários MB; a aparência é a mesma.
- **XMLDSig**: `fiscal-crypto` em Rust puro foi escolhido em vez de `xmlsec`/`openssl` (bibliotecas nativas, build complexo e risco de C14N divergente). A assinatura usa RSA-SHA1 + C14N 1.0 do `<infNFe>`, exigidos pelo schema.

## Estrutura do projeto

```text
OkamisNyF/
├── assets/
│   ├── logo.png          # logo usada na GUI, no ícone da janela e nos PDFs
│   └── logo.ico          # ícone do executável gerado a partir da logo.png
├── scripts/
│   └── gerar_icone.ps1   # recria o logo.ico a partir do logo.png
├── src/
│   ├── main.rs           # inicialização do eframe e ícone da janela
│   ├── app.rs            # interface egui, painel fiscal, ações e persistência
│   ├── boleto.rs         # leitura/validação do boleto e codificação ITF
│   ├── model.rs          # estruturas, cálculos, validação, JSON e contador
│   ├── pdf.rs            # geração e layout do PDF comercial
│   ├── danfe.rs          # DANFE NF-e/NFC-e em PDF com QR Code
│   ├── documento.rs      # emitente/destinatário tipados, CPF/CNPJ, série, UF/IBGE
│   ├── certificado.rs    # PKCS#12, senha (UI/env/.env), assinatura e vínculo
│   ├── fiscal.rs         # configuração fiscal, XML 4.00, assinatura, QR, persistência
│   ├── sefaz.rs          # SOAP 1.2 + mTLS, serviços SEFAZ e inutilização
│   └── theme.rs          # paleta preta/azul, estilos e botões
├── build.rs              # embute ícone e versão no executável do Windows
├── Cargo.toml
├── Cargo.lock
├── .gitignore
└── README.md
```

## Dependências principais

- `eframe` 0.38.1 (sem defaults; `glow`, `default_fonts`, `clipboard`) — interface.
- `printpdf` 0.14.0 (sem defaults; `png`) — PDF comercial e DANFE.
- `image` 0.25.10 (`png`) — leitura da logo.
- `qrcode` 0.14 (sem defaults) — QR Code desenhado em vetor no DANFE.
- `serde`/`serde_json`/`chrono`/`rfd` — JSON, datas e diálogos.
- `fiscal-core` 0.7.3, `fiscal-crypto` 0.5.0, `fiscal-sefaz` 0.7.1 (sem defaults) — XML, assinatura e URLs/serviços SEFAZ.
- `ureq` 2.12 (`native-tls`) e `native-tls` 0.2 — HTTPS com TLS mútuo (Schannel no Windows).
- `thiserror` 2 — erros tipados.
- `build.rs` não usa crates extras.

## Testes

`cargo test --offline` cobre 72 casos, entre eles:

- cálculos, validações, JSON, contador, boleto ITF e PDF comercial;
- validação de CPF/CNPJ (DVs), série por tipo de emitente (CNPJ 000–889, CPF 920–969) e endereço/UF/IBGE;
- emitente CNPJ/CPF nos 4 casos (55/65) em homologação, incluindo `<emit>`, `<dest>` CPF/CNPJ e chave com CPF preenchido com zeros;
- layout PL_010 (IBS/CBS) vs PL_009, validações de CSC, QR v2/v3 online e rejeição de v3 offline;
- contingência offline (`tpEmis=9`) e QR v2;
- explicações de cStat 126, 225, 401, 495, 560 e 781, denegação e autorização;
- persistência de XML assinado, `nfeProc`, protocolo e `ProcInutNFe`;
- envelopes SOAP, SOAPAction, endpoints por UF/modelo e parsing de respostas/erros;
- conferência e-CNPJ/e-CPF, certificado expirado/futuro, senha via UI/ambiente/`.env`;
- geração de DANFE NF-e/NFC-e com QR Code e paginação.

## Limitações

- O PDF comercial não tem validade fiscal; o XML autorizado (`nfeProc`) é o documento fiscal.
- Não há emissão de NFF (Nota Fiscal Fácil / `tpEmis=3`); emitente CPF usa o fluxo próprio com série 920–969.
- Não há suporte a eventos de cancelamento/CC-e, distribuição DF-e, reforma com grupos de IS/alíquota específica além dos campos PL_010 coletados, nem CST/CSOSN com substituição tributária (10/30/70, 201/202/203).
- O emissor não calcula automaticamente alíquotas por UF/produto; o usuário informa os valores reais (ver checklist abaixo).
- O layout do PDF usa fontes padrão Helvetica (WinAnsi); caracteres fora dessa codificação são substituídos por `?` no PDF.
- O código de pagamento do boleto é apenas validado e impresso; o app não gera boletos nem consulta bancos.

## Checklist de dados reais pendentes

Antes de emitir em **PRODUÇÃO**, confira com o contador/SEFAZ da UF:

- [ ] Certificado A1 válido do emitente: e-CNPJ para CNPJ ou e-CPF para CPF, com senha sob variável de ambiente/`.env`.
- [ ] Inscrição Estadual (IE) do emitente e do destinatário (quando contribuinte) e CRT/regime corretos.
- [ ] Série autorizada (CNPJ 000–889; CPF 920–969) e numeração inicial sem buracos.
- [ ] Código IBGE do município, CEP, UF e endereço completos do emitente/destinatário.
- [ ] Natureza da operação, CFOP conforme a operação (interna/interestadual, consumidor final, contribuinte).
- [ ] NCM real de cada produto e unidade comercial.
- [ ] CST/CSOSN de ICMS conforme o regime (Simples: 101/102/103/300/400/500/900; Normal: 00/20/40/41/50/60/90) e alíquota de ICMS da UF.
- [ ] CST de PIS/COFINS e alíquotas aplicáveis ao regime (monofásico, alíquota zero etc.).
- [ ] Layout PL_010 (IBS/CBS): CST de IBS/CBS, cClassTrib e alíquotas IBS UF/Município/CBS conforme a UF e o cronograma vigente. Só desmarque PL_010 se a UF aceitar o PL_009.
- [ ] CSC (id e token) da NFC-e obtido no portal da SEFAZ da UF; token não é salvo no JSON.
- [ ] Forma de pagamento (`tPag`) e demais dados de pagamento reais.
- [ ] URL/ambiente da SEFAZ da UF (homologação x produção) e liberação de rede/firewall para HTTPS mútuo.
- [ ] Testes prévios em homologação da UF e validação do XML contra o XSD vigente antes de produção.
