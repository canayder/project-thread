//! Fetches the language model once and keeps it beside the notes. It is too large to put in the
//! installer. Nothing about the notes is sent.

use sha2::{Digest, Sha256};
use std::error::Error;
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::path::Path;
use std::time::Duration;
use ureq::tls::{RootCerts, TlsConfig};

/// Names the exact files below. Notes read by any other model are read again.
pub const VERSION: &str = "embeddinggemma-300m-q4-1";

pub const MODEL: &str = "model_q4.onnx";
pub const PIECES: &str = "tokenizer.model";

const SOURCE: &str = "https://huggingface.co/onnx-community/embeddinggemma-300m-ONNX/resolve/5090578d9565bb06545b4552f76e6bc2c93e4a66";

struct Wanted {
    path: &'static str,
    name: &'static str,
    size: u64,
    sha256: &'static str,
}

/// The largest comes last, so its presence means that everything is there.
const FILES: [Wanted; 3] = [
    Wanted {
        path: "tokenizer.model",
        name: PIECES,
        size: 4_689_074,
        sha256: "1299c11d7cf632ef3b4e11937501358ada021bbdf7c47638d13c0ee982f2e79c",
    },
    Wanted {
        path: "onnx/model_q4.onnx",
        name: MODEL,
        size: 519_322,
        sha256: "ad1dfee81a70f7944b9b9d1cc6e48075b832881cf33fab2f2b248be78f3f0043",
    },
    Wanted {
        path: "onnx/model_q4.onnx_data",
        name: "model_q4.onnx_data",
        size: 196_725_760,
        sha256: "599962c3143b040de2dd05e5975be3e9091dd067cacc6a8f7186e3203bab9e02",
    },
];

/// Trusts what the computer trusts. Virus scanners that check web traffic need that.
pub fn trust() -> TlsConfig {
    TlsConfig::builder().root_certs(RootCerts::PlatformVerifier).build()
}

pub fn ready(folder: &Path) -> bool {
    FILES.iter().all(|file| folder.join(file.name).is_file())
}

/// Fetches what is missing, carrying on where an earlier try stopped.
pub fn fetch(folder: &Path) -> Result<(), Box<dyn Error + Send + Sync>> {
    fs::create_dir_all(folder)?;
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .tls_config(trust())
        .timeout_connect(Some(Duration::from_secs(20)))
        .timeout_recv_response(Some(Duration::from_secs(30)))
        .build()
        .into();
    for file in FILES.iter().filter(|file| !folder.join(file.name).is_file()) {
        let part = folder.join(format!("{}.part", file.name));
        let have = fs::metadata(&part).map_or(0, |part| part.len());
        if have < file.size {
            let mut response = agent
                .get(format!("{SOURCE}/{}", file.path))
                .header("Range", format!("bytes={have}-"))
                .call()?;
            // A server may answer with the whole file instead of the rest of it.
            let resumed = response.status() == 206;
            let mut output = OpenOptions::new()
                .create(true)
                .write(true)
                .append(resumed)
                .truncate(!resumed)
                .open(&part)?;
            let mut body = response.body_mut().with_config().limit(file.size + 1).reader();
            std::io::copy(&mut body, &mut output)?;
            output.flush()?;
        }
        if sha256(&part)? != file.sha256 {
            fs::remove_file(&part)?;
            return Err(format!("{} arrived damaged", file.name).into());
        }
        fs::rename(&part, folder.join(file.name))?;
    }
    Ok(())
}

fn sha256(path: &Path) -> std::io::Result<String> {
    let mut file = File::open(path)?;
    let mut hash = Sha256::new();
    let mut buffer = vec![0; 1 << 20];
    loop {
        let read = file.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        hash.update(&buffer[..read]);
    }
    Ok(hash.finalize().iter().map(|byte| format!("{byte:02x}")).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "downloads 200 MB"]
    fn fetches_the_model_and_carries_on_after_a_break() {
        let folder = std::env::temp_dir().join("project-thread-model-test");
        let _ = fs::remove_dir_all(&folder);
        fetch(&folder).unwrap();
        assert!(ready(&folder));
        let name = "model_q4.onnx_data";
        let whole = fs::read(folder.join(name)).unwrap();
        fs::remove_file(folder.join(name)).unwrap();
        fs::write(folder.join(format!("{name}.part")), &whole[..whole.len() / 2]).unwrap();
        assert!(!ready(&folder));
        fetch(&folder).unwrap();
        assert!(ready(&folder));
        fs::remove_dir_all(&folder).unwrap();
    }
}
