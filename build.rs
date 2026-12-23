//! Embute o ícone e os metadados do executável no Windows.
//!
//! O recurso é gerado com `windres` (toolchain GNU) ou `rc.exe` (toolchain MSVC)
//! a partir de `assets/logo.ico`. Se a ferramenta não estiver disponível, o build
//! continua sem o ícone, apenas com um aviso.

use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=assets/logo.ico");

    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    if let Err(erro) = compilar_recursos() {
        println!(
            "cargo:warning=Não foi possível embutir o ícone no executável ({erro}); o build continuará sem o recurso."
        );
    }
}

fn compilar_recursos() -> Result<(), String> {
    let raiz = PathBuf::from(env::var("CARGO_MANIFEST_DIR").map_err(|e| e.to_string())?);
    let out_dir = PathBuf::from(env::var("OUT_DIR").map_err(|e| e.to_string())?);
    let icone = raiz.join("assets").join("logo.ico");
    if !icone.is_file() {
        return Err("assets/logo.ico não encontrado".to_string());
    }

    let rc = out_dir.join("okamis_notas.rc");
    fs::write(&rc, conteudo_rc(&icone))
        .map_err(|e| format!("falha ao escrever o arquivo .rc: {e}"))?;

    match env::var("CARGO_CFG_TARGET_ENV")
        .unwrap_or_default()
        .as_str()
    {
        "gnu" => compilar_gnu(&rc, &out_dir, &raiz),
        "msvc" => compilar_msvc(&rc, &out_dir),
        outro => Err(format!("ambiente de link '{outro}' não suportado")),
    }
}

fn conteudo_rc(icone: &Path) -> String {
    let caminho = icone.to_string_lossy().replace('\\', "/");
    let versao = env::var("CARGO_PKG_VERSION").unwrap_or_else(|_| "0.1.0".to_string());
    let numeros: Vec<u16> = versao
        .split(|caractere: char| !caractere.is_ascii_digit())
        .filter(|parte| !parte.is_empty())
        .filter_map(|parte| parte.parse().ok())
        .collect();
    let componente = |indice: usize| numeros.get(indice).copied().unwrap_or(0);
    let versao_vs = format!(
        "{},{},{},{}",
        componente(0),
        componente(1),
        componente(2),
        componente(3)
    );

    format!(
        r#"1 ICON "{caminho}"

1 VERSIONINFO
FILEVERSION {versao_vs}
PRODUCTVERSION {versao_vs}
FILEFLAGSMASK 0x3fL
FILEFLAGS 0x0L
FILEOS 0x40004L
FILETYPE 0x1L
FILESUBTYPE 0x0L
BEGIN
    BLOCK "StringFileInfo"
    BEGIN
        BLOCK "040904B0"
        BEGIN
            VALUE "CompanyName", "Okamis"
            VALUE "FileDescription", "Gerador de Notas Fiscais"
            VALUE "FileVersion", "{versao}"
            VALUE "InternalName", "okamis-notas"
            VALUE "LegalCopyright", "Okamis"
            VALUE "OriginalFilename", "okamis-notas.exe"
            VALUE "ProductName", "Okamis Notas"
            VALUE "ProductVersion", "{versao}"
        END
    END
    BLOCK "VarFileInfo"
    BEGIN
        VALUE "Translation", 0x409, 1200
    END
END
"#
    )
}

fn compilar_gnu(rc: &Path, out_dir: &Path, raiz: &Path) -> Result<(), String> {
    let objeto = out_dir.join("okamis_notas_res.o");
    let windres = env::var_os("WINDRES")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("windres.exe"));
    let preprocessador = criar_preprocessador(out_dir)?;

    let saida = Command::new(&windres)
        .arg("-I")
        .arg(raiz)
        .arg(format!("--preprocessor={}", preprocessador.display()))
        .arg(rc)
        .arg("-O")
        .arg("coff")
        .arg("-o")
        .arg(&objeto)
        .output()
        .map_err(|e| format!("windres não pôde ser executado: {e}"))?;

    if !saida.status.success() {
        let detalhe = String::from_utf8_lossy(&saida.stderr);
        return Err(format!("windres falhou: {}", detalhe.trim()));
    }

    println!("cargo:rustc-link-arg={}", objeto.display());
    Ok(())
}

/// O `.rc` gerado não usa `#include` nem macros, então um pré-processador de
/// passagem (que apenas copia o arquivo) evita depender do `gcc`, que o
/// `windres` tentaria chamar por padrão. O caminho do `.cmd` não pode ter
/// espaços, pois o windres monta a linha de comando do pré-processador sem aspas.
fn criar_preprocessador(out_dir: &Path) -> Result<PathBuf, String> {
    const CONTEUDO: &str = "@echo off\r\nsetlocal\r\nset \"ultimo=\"\r\nfor %%A in (%*) do set \"ultimo=%%~A\"\r\nif not defined ultimo exit /b 1\r\ntype \"%ultimo%\"\r\n";

    let diretorios = [out_dir.to_path_buf(), env::temp_dir()];
    let diretorio = diretorios
        .into_iter()
        .find(|caminho| {
            !caminho
                .to_string_lossy()
                .chars()
                .any(|caractere| caractere.is_whitespace())
        })
        .ok_or_else(|| "nenhum diretório temporário sem espaços no caminho".to_string())?;

    let caminho = diretorio.join(format!("okamis_preproc_{}.cmd", std::process::id()));
    fs::write(&caminho, CONTEUDO)
        .map_err(|e| format!("falha ao criar o pré-processador do windres: {e}"))?;
    Ok(caminho)
}

fn compilar_msvc(rc: &Path, out_dir: &Path) -> Result<(), String> {
    let recurso = out_dir.join("okamis_notas_res.res");
    let rc_exe = localizar_rc().ok_or_else(|| "rc.exe não encontrado".to_string())?;

    let saida = Command::new(&rc_exe)
        .arg("/nologo")
        .arg(format!("/fo{}", recurso.display()))
        .arg(rc)
        .output()
        .map_err(|e| format!("rc.exe não pôde ser executado: {e}"))?;

    if !saida.status.success() {
        let detalhe = String::from_utf8_lossy(&saida.stderr);
        return Err(format!("rc.exe falhou: {}", detalhe.trim()));
    }

    println!("cargo:rustc-link-arg={}", recurso.display());
    Ok(())
}

fn localizar_rc() -> Option<PathBuf> {
    if let Some(caminho) = env::var_os("RC") {
        let caminho = PathBuf::from(caminho);
        if caminho.is_file() {
            return Some(caminho);
        }
    }

    if let Some(kits) = env::var_os("ProgramFiles(x86)").or_else(|| env::var_os("ProgramFiles")) {
        let base = PathBuf::from(kits)
            .join("Windows Kits")
            .join("10")
            .join("bin");
        if let Ok(entradas) = fs::read_dir(&base) {
            let mut versoes: Vec<PathBuf> = entradas
                .flatten()
                .map(|entrada| entrada.path())
                .filter(|caminho| caminho.is_dir())
                .collect();
            versoes.sort();

            let arquitetura = match env::var("CARGO_CFG_TARGET_ARCH").as_deref() {
                Ok("x86") => "x86",
                Ok("aarch64") => "arm64",
                _ => "x64",
            };
            for versao in versoes.iter().rev() {
                let rc = versao.join(arquitetura).join("rc.exe");
                if rc.is_file() {
                    return Some(rc);
                }
            }
        }
    }

    Some(PathBuf::from("rc.exe"))
}
