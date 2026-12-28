//! Fetches the models once and keeps them beside the notes. They are too large to put in the
//! installer. Nothing about the notes is sent.

use sha2::{Digest, Sha256};
use std::error::Error;
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::path::Path;
use std::time::Duration;
use ureq::tls::{RootCerts, TlsConfig};

/// Names the exact files of `MEANING`. Notes read by any other model are read again.
pub const VERSION: &str = "embeddinggemma-300m-q4-1";

pub const MODEL: &str = "model_q4.onnx";
pub const PIECES: &str = "tokenizer.model";

pub const SPEECH_ENCODER: &str = "encoder.onnx";
pub const SPEECH_DECODER: &str = "decoder.onnx";
pub const SPEECH_JOINT: &str = "joint.onnx";
pub const SPEECH_PIECES: &str = "vocab.txt";

pub struct Model {
    /// The name of its folder, which changes when its files do.
    pub folder: &'static str,
    source: &'static str,
    /// The largest comes last, so its presence means that everything is there.
    files: &'static [Wanted],
}

type Fallible<T> = Result<T, Box<dyn Error + Send + Sync>>;

struct Wanted {
    path: &'static str,
    name: &'static str,
    size: u64,
    sha256: &'static str,
}

/// Says what notes are about.
pub const MEANING: Model = Model {
    folder: VERSION,
    source: "https://huggingface.co/onnx-community/embeddinggemma-300m-ONNX/resolve/5090578d9565bb06545b4552f76e6bc2c93e4a66",
    files: &[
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
    ],
};

/// Turns speech into text.
pub const SPEECH: Model = Model {
    folder: "nemotron-3.5-asr-streaming-0.6b-int4-1",
    source: "https://huggingface.co/onnx-community/nemotron-3.5-asr-streaming-0.6b-onnx-int4/resolve/8364d9e2dd9da23789b480bdbba9e423717e42ee",
    files: &[
        Wanted {
            path: "vocab.txt",
            name: "vocab.txt",
            size: 64_024,
            sha256: "ca88922ac5a92c911b79985b69634d7a4c2ef604d61b71bbe2982210dd77cd43",
        },
        Wanted {
            path: "decoder.onnx",
            name: "decoder.onnx",
            size: 4_696,
            sha256: "6a9f608dcbab71ebd81ffa4c198e82a5b6bb10f1c1830a94c752c5f543454df3",
        },
        Wanted {
            path: "joint.onnx",
            name: "joint.onnx",
            size: 2_136,
            sha256: "e2c7d2fa40a243bf82eaca36c15698c52129de9361d2875d7f223f67fcd9482d",
        },
        Wanted {
            path: "encoder.onnx",
            name: "encoder.onnx",
            size: 2_677_548,
            sha256: "0b05217594ec0bda442e43a90a298ac2471a3bdcea9b169de34214e61a730e17",
        },
        Wanted {
            path: "joint.onnx.data",
            name: "joint.onnx.data",
            size: 37_830_656,
            sha256: "2e0fb1c060f3777a1a76e78d5589dd54f01505a06dffbd2588e315508b402c12",
        },
        Wanted {
            path: "decoder.onnx.data",
            name: "decoder.onnx.data",
            size: 59_785_216,
            sha256: "e5fd55cbeeb268f9d383e2ee72735b9fbbb13aea4bc7cd38cb73b8e16f1366c7",
        },
        Wanted {
            path: "encoder.onnx.data",
            name: "encoder.onnx.data",
            size: 690_089_984,
            sha256: "2f27295855aeb99ab1f8cd2254418d9ad7a087ea8dbe85f5596b4d887ea7d630",
        },
    ],
};

/// Trusts what the computer trusts. Virus scanners that check web traffic need that.
pub fn trust() -> TlsConfig {
    TlsConfig::builder().root_certs(RootCerts::PlatformVerifier).build()
}

impl Model {
    pub fn ready(&self, folder: &Path) -> bool {
        self.files.iter().all(|file| folder.join(file.name).is_file())
    }

    pub fn names(&self) -> impl Iterator<Item = &'static str> {
        self.files.iter().map(|file| file.name)
    }

    /// In bytes.
    pub fn size(&self) -> u64 {
        self.files.iter().map(|file| file.size).sum()
    }

    /// Fetches what is missing, carrying on where an earlier try stopped. `progress` is told how
    /// many bytes are there so far.
    pub fn fetch(&self, folder: &Path, mut progress: impl FnMut(u64)) -> Fallible<()> {
        fs::create_dir_all(folder)?;
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .tls_config(trust())
            .timeout_connect(Some(Duration::from_secs(20)))
            .timeout_recv_response(Some(Duration::from_secs(30)))
            // A connection that has gone quiet is given up in the end, and the next try carries on.
            .timeout_recv_body(Some(Duration::from_secs(1800)))
            .build()
            .into();
        let mut done = 0;
        for file in self.files {
            if !folder.join(file.name).is_file() {
                let url = format!("{}/{}", self.source, file.path);
                fetch_file(&agent, &url, file, folder, &mut |have| progress(done + have))?;
            }
            done += file.size;
            progress(done);
        }
        Ok(())
    }
}

fn fetch_file(
    agent: &ureq::Agent,
    url: &str,
    file: &Wanted,
    folder: &Path,
    progress: &mut dyn FnMut(u64),
) -> Fallible<()> {
    let part = folder.join(format!("{}.part", file.name));
    let mut have = fs::metadata(&part).map_or(0, |part| part.len());
    if have < file.size {
        let mut response = agent.get(url).header("Range", format!("bytes={have}-")).call()?;
        // A server may answer with the whole file instead of the rest of it.
        let resumed = response.status() == 206;
        if !resumed {
            have = 0;
        }
        let mut output = OpenOptions::new()
            .create(true)
            .write(true)
            .append(resumed)
            .truncate(!resumed)
            .open(&part)?;
        let mut body = response.body_mut().with_config().limit(file.size + 1).reader();
        let mut buffer = vec![0; 1 << 18];
        loop {
            let read = body.read(&mut buffer)?;
            if read == 0 {
                break;
            }
            output.write_all(&buffer[..read])?;
            have += read as u64;
            progress(have);
        }
        output.flush()?;
        if have < file.size {
            // The part is kept for the next try.
            return Err(format!("{} arrived incomplete", file.name).into());
        }
    }
    if sha256(&part)? != file.sha256 {
        fs::remove_file(&part)?;
        return Err(format!("{} arrived damaged", file.name).into());
    }
    fs::rename(&part, folder.join(file.name))?;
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
    use std::io::{BufRead, BufReader};
    use std::net::TcpListener;
    use std::path::PathBuf;
    use std::thread;

    const TEXT: &str = "one two three four five six";

    fn wanted() -> Wanted {
        Wanted {
            path: "text",
            name: "text",
            size: TEXT.len() as u64,
            sha256: "bab7fd6e5bd624f4ea0c33f7e7219262a6fa93a945a8964d9f110148286b7b37",
        }
    }

    fn empty_folder(name: &str) -> PathBuf {
        let folder = std::env::temp_dir().join(format!("notecluster-{name}"));
        let _ = fs::remove_dir_all(&folder);
        fs::create_dir_all(&folder).unwrap();
        folder
    }

    /// Answers one request with `status` and `body`, and says which part was asked for.
    fn serve(status: &'static str, body: &'static str) -> (String, thread::JoinHandle<String>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/text", listener.local_addr().unwrap());
        let asked = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let lines = BufReader::new(stream.try_clone().unwrap()).lines();
            let request: Vec<String> =
                lines.map(Result::unwrap).take_while(|line| !line.is_empty()).collect();
            write!(stream, "HTTP/1.1 {status}\r\nConnection: close\r\n\r\n{body}").unwrap();
            let range = request.iter().find(|line| line.to_lowercase().starts_with("range"));
            range.unwrap().split_once(": ").unwrap().1.to_string()
        });
        (url, asked)
    }

    fn agent() -> ureq::Agent {
        ureq::Agent::config_builder().proxy(None).build().into()
    }

    #[test]
    fn a_download_that_broke_off_carries_on() {
        let folder = empty_folder("resume");
        let (url, asked) = serve("206 Partial Content", &TEXT[..10]);
        let mut seen = Vec::new();
        let first = fetch_file(&agent(), &url, &wanted(), &folder, &mut |have| seen.push(have));
        assert!(first.unwrap_err().to_string().contains("incomplete"));
        assert_eq!(asked.join().unwrap(), "bytes=0-");
        assert!(!folder.join("text").exists());

        let (url, asked) = serve("206 Partial Content", &TEXT[10..]);
        fetch_file(&agent(), &url, &wanted(), &folder, &mut |have| seen.push(have)).unwrap();
        assert_eq!(asked.join().unwrap(), "bytes=10-");
        assert_eq!(fs::read_to_string(folder.join("text")).unwrap(), TEXT);
        assert_eq!(seen, [10, TEXT.len() as u64]);
        fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn a_server_that_sends_everything_again_is_fine() {
        let folder = empty_folder("again");
        fs::write(folder.join("text.part"), "one two").unwrap();
        let (url, asked) = serve("200 OK", TEXT);
        fetch_file(&agent(), &url, &wanted(), &folder, &mut |_| ()).unwrap();
        assert_eq!(asked.join().unwrap(), "bytes=7-");
        assert_eq!(fs::read_to_string(folder.join("text")).unwrap(), TEXT);
        fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn a_damaged_download_is_thrown_away() {
        let folder = empty_folder("damaged");
        let (url, _asked) = serve("200 OK", "one two three four five sex");
        let result = fetch_file(&agent(), &url, &wanted(), &folder, &mut |_| ());
        assert!(result.unwrap_err().to_string().contains("damaged"));
        assert_eq!(fs::read_dir(&folder).unwrap().count(), 0);
        fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    #[ignore = "downloads 200 MB"]
    fn fetches_the_model_and_carries_on_after_a_break() {
        let folder = empty_folder("model-test");
        MEANING.fetch(&folder, |_| ()).unwrap();
        assert!(MEANING.ready(&folder));
        let name = "model_q4.onnx_data";
        let whole = fs::read(folder.join(name)).unwrap();
        fs::remove_file(folder.join(name)).unwrap();
        fs::write(folder.join(format!("{name}.part")), &whole[..whole.len() / 2]).unwrap();
        assert!(!MEANING.ready(&folder));
        let mut seen = 0;
        MEANING.fetch(&folder, |have| seen = have).unwrap();
        assert!(MEANING.ready(&folder));
        assert_eq!(seen, MEANING.size());
        fs::remove_dir_all(&folder).unwrap();
    }
}
