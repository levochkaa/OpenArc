//! Signs releases for the Windows and Linux updater and writes their feed (docs/releasing.md):
//!
//! ```text
//! openarc-update-tool keygen --out FILE                      a throwaway key: the seed to FILE, the public key out
//! openarc-update-tool public-key [--key-file FILE]           the key's public half
//! openarc-update-tool sign [--key-file FILE] PATH            the file's signature, base64
//! openarc-update-tool verify --public-key KEY --signature SIG PATH
//! openarc-update-tool feed --os OS --version V --build N [--notes FILE] [--page URL] [--published RFC3339]
//!     [--base-url URL] [--key-file FILE] --asset KIND[/EDITION]:ARCH:PATH[:URL]...
//! ```
//!
//! Apps from before editions install the first asset of their kind and processor, so the edition that carries every
//! engine they had goes first.
//! The private key comes from `--key-file` (base64, as Sparkle's `generate_keys -x` writes it) or from
//! `OPENARC_UPDATE_PRIVATE_KEY`. An asset's URL defaults to `<base>/downloads/<file name>`, the server's download
//! proxy (`https://api.openarcbrowser.app`).

use std::path::Path;

use anyhow::{Context, Result, bail};
use openarc_update::{Asset, Feed, SigningKey};

fn main() {
    if let Err(error) = run(std::env::args().skip(1).collect()) {
        eprintln!("error: {error:#}");
        std::process::exit(1);
    }
}

/// `--name value` options and the rest, in order.
struct Arguments {
    options: Vec<(String, String)>,
    rest: Vec<String>,
}

impl Arguments {
    fn parse(arguments: Vec<String>) -> Result<Self> {
        let (mut options, mut rest) = (Vec::new(), Vec::new());
        let mut arguments = arguments.into_iter();
        while let Some(argument) = arguments.next() {
            match argument.strip_prefix("--") {
                Some(name) => {
                    let value = arguments.next().with_context(|| format!("--{name} needs a value"))?;
                    options.push((name.to_owned(), value));
                }
                None => rest.push(argument),
            }
        }
        Ok(Self { options, rest })
    }

    fn value(&self, name: &str) -> Option<&str> {
        self.options.iter().rev().find(|(option, _)| option == name).map(|(_, value)| value.as_str())
    }

    fn required(&self, name: &str) -> Result<&str> {
        self.value(name).with_context(|| format!("--{name} is required"))
    }

    fn all(&self, name: &str) -> impl Iterator<Item = &str> {
        self.options.iter().filter(move |(option, _)| option == name).map(|(_, value)| value.as_str())
    }

    fn key(&self) -> Result<SigningKey> {
        let text = match self.value("key-file") {
            Some(path) => std::fs::read_to_string(path).with_context(|| format!("cannot read {path}"))?,
            None => std::env::var("OPENARC_UPDATE_PRIVATE_KEY")
                .context("give the private key with --key-file or OPENARC_UPDATE_PRIVATE_KEY")?,
        };
        SigningKey::from_base64(&text)
    }

    fn path(&self) -> Result<&str> {
        match self.rest.as_slice() {
            [path] => Ok(path),
            _ => bail!("give one file"),
        }
    }
}

fn run(mut arguments: Vec<String>) -> Result<()> {
    if arguments.is_empty() {
        bail!("usage: openarc-update-tool keygen|public-key|sign|verify|feed ...");
    }
    let command = arguments.remove(0);
    let arguments = Arguments::parse(arguments)?;
    match command.as_str() {
        "keygen" => {
            let out = arguments.required("out")?;
            let mut seed = [0u8; 32];
            getrandom::fill(&mut seed).map_err(|error| anyhow::anyhow!("no random bytes: {error}"))?;
            let seed = SigningKey::generate_seed(seed);
            write_private(Path::new(out), &seed)?;
            println!("{}", SigningKey::from_base64(&seed)?.public_key());
        }
        "public-key" => println!("{}", arguments.key()?.public_key()),
        "sign" => {
            let bytes = std::fs::read(arguments.path()?)?;
            println!("{}", arguments.key()?.sign(&bytes));
        }
        "verify" => {
            let bytes = std::fs::read(arguments.path()?)?;
            openarc_update::verify_signature(
                &bytes,
                arguments.required("signature")?,
                arguments.required("public-key")?,
            )?;
            println!("ok");
        }
        "feed" => println!("{}", serde_json::to_string_pretty(&feed(&arguments)?)?),
        other => bail!("unknown command {other}"),
    }
    Ok(())
}

fn write_private(path: &Path, seed: &str) -> Result<()> {
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut file = options.open(path).with_context(|| format!("cannot create {}", path.display()))?;
    std::io::Write::write_all(&mut file, seed.as_bytes())?;
    Ok(())
}

fn feed(arguments: &Arguments) -> Result<Feed> {
    let key = arguments.key()?;
    let base = arguments.value("base-url").unwrap_or(openarc_update::SERVER).trim_end_matches('/');
    let mut assets = Vec::new();
    for asset in arguments.all("asset") {
        let mut parts = asset.splitn(4, ':');
        let (Some(kind), Some(arch), Some(path)) = (parts.next(), parts.next(), parts.next()) else {
            bail!("--asset {asset}: expected KIND[/EDITION]:ARCH:PATH[:URL]");
        };
        let (kind, edition) = kind.split_once('/').map_or((kind, None), |(kind, edition)| (kind, Some(edition)));
        if let Some(edition) = edition.filter(|edition| !openarc_update::EDITIONS.contains(edition)) {
            bail!("--asset {asset}: unknown edition {edition}");
        }
        let bytes = std::fs::read(path).with_context(|| format!("cannot read {path}"))?;
        let name = Path::new(path).file_name().context("an asset needs a file name")?.to_string_lossy().into_owned();
        let url = parts.next().map(str::to_owned).unwrap_or_else(|| format!("{base}/downloads/{name}"));
        assets.push(Asset {
            kind: kind.to_owned(),
            arch: arch.to_owned(),
            edition: edition.map(str::to_owned),
            url,
            size: bytes.len() as u64,
            sha256: openarc_update::sha256_hex(&bytes),
            signature: key.sign(&bytes),
            name,
        });
    }
    if assets.is_empty() {
        bail!("give at least one --asset");
    }
    let os = arguments.required("os")?;
    if !matches!(os, "windows" | "linux") {
        bail!("--os must be windows or linux");
    }
    let build = arguments.required("build")?;
    Ok(Feed {
        version: arguments.required("version")?.to_owned(),
        build: build.parse().with_context(|| format!("--build {build} is not a number"))?,
        published: arguments.value("published").map(str::to_owned),
        notes: arguments
            .value("notes")
            .map(|path| std::fs::read_to_string(path).with_context(|| format!("cannot read {path}")))
            .transpose()?,
        page: arguments.value("page").map(str::to_owned),
        assets,
    })
}
