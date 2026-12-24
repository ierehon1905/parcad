//! A renderer kept running while somebody turns the part: it holds the part on
//! the graphics card and answers each look with the picture so far, which a
//! still camera refines and a moved one starts again.
//!
//! The process on the other end is `parcad-photo-gpu --live`. Each message
//! either way is a JSON line's length, the JSON, a payload's length and the
//! payload, the lengths as little-endian u32.

use crate::{encode, Eye, Photo, PhotoError, Processor, MAX_SIDE_PX};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use std::io::{self, Read, Write};
use std::process::{Child, ChildStdin, Stdio};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::Duration;

/// A card that has not answered by now has hung; the first look also waits for its shaders.
const ANSWER_WITHIN: Duration = Duration::from_secs(20);

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(tag = "ask", rename_all = "snake_case")]
pub enum Ask {
    /// The payload is an encoded [`Photo`]: the part, dressed and on its stage.
    Stage,
    Look(Look),
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Look {
    pub eye: Eye,
    pub width: u32,
    pub height: u32,
    /// The camera is on its way: a quick picture now over a better one later.
    pub moving: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Answer {
    pub card: String,
    pub samples: u32,
    /// Nothing more will change until the camera does.
    pub settled: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

const MOST_BYTES: usize = 1 << 30;

pub fn send(to: &mut impl Write, message: &impl Serialize, payload: &[u8]) -> io::Result<()> {
    let json = serde_json::to_vec(message)?;
    for part in [&json[..], payload] {
        to.write_all(&(part.len() as u32).to_le_bytes())?;
        to.write_all(part)?;
    }
    to.flush()
}

pub fn receive<T: DeserializeOwned>(from: &mut impl Read) -> io::Result<(T, Vec<u8>)> {
    let mut part = || -> io::Result<Vec<u8>> {
        let mut length = [0; 4];
        from.read_exact(&mut length)?;
        let length = u32::from_le_bytes(length) as usize;
        if length > MOST_BYTES {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "a message longer than any picture"));
        }
        let mut bytes = vec![0; length];
        from.read_exact(&mut bytes)?;
        Ok(bytes)
    };
    let message = serde_json::from_slice(&part()?)?;
    Ok((message, part()?))
}

/// The host's end of one running renderer.
pub struct Live {
    child: Child,
    asks: ChildStdin,
    answers: Receiver<io::Result<(Answer, Vec<u8>)>>,
    pub card: String,
}

impl Live {
    pub fn start(photo: &Photo) -> Result<Live, PhotoError> {
        photo.check()?;
        let mut command = Processor::Gpu.command()?;
        let mut child = command
            .arg("--live")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| PhotoError::Missing(format!("could not start {}: {e}", command.get_program().display())))?;
        let asks = child.stdin.take().expect("stdin was piped");
        let mut said = child.stdout.take().expect("stdout was piped");
        let (tell, answers) = std::sync::mpsc::channel();
        std::thread::spawn(move || loop {
            let answer = receive(&mut said);
            let over = answer.is_err();
            if tell.send(answer).is_err() || over {
                break;
            }
        });
        let mut live = Live { child, asks, answers, card: String::new() };
        live.stage(photo)?;
        Ok(live)
    }

    /// Puts another part, or the same one dressed otherwise, where the last stood.
    pub fn stage(&mut self, photo: &Photo) -> Result<(), PhotoError> {
        photo.check()?;
        let (answer, _) = self.ask(&Ask::Stage, &encode(photo))?;
        self.card = answer.card;
        Ok(())
    }

    /// The picture from there so far: RGBA, rows from the top. Empty where the samples added change too little to show.
    pub fn look(&mut self, look: Look) -> Result<(Answer, Vec<u8>), PhotoError> {
        if [look.width, look.height].iter().any(|side| !(1..=MAX_SIDE_PX).contains(side)) {
            return Err(PhotoError::Refused(format!("a photo is 1 to {MAX_SIDE_PX} px on each side; {}×{} was asked for", look.width, look.height)));
        }
        self.ask(&Ask::Look(look), &[])
    }

    fn ask(&mut self, ask: &Ask, payload: &[u8]) -> Result<(Answer, Vec<u8>), PhotoError> {
        send(&mut self.asks, ask, payload).map_err(|e| PhotoError::Crashed(format!("it is gone ({e})")))?;
        match self.answers.recv_timeout(ANSWER_WITHIN) {
            Ok(Ok((Answer { error: Some(why), .. }, _))) => Err(PhotoError::Crashed(why)),
            Ok(Ok(answer)) => Ok(answer),
            Ok(Err(e)) => Err(PhotoError::Crashed(format!("it stopped ({e})"))),
            Err(RecvTimeoutError::Timeout) => Err(PhotoError::TimedOut { seconds: ANSWER_WITHIN.as_secs() }),
            Err(RecvTimeoutError::Disconnected) => Err(PhotoError::Crashed("it stopped".into())),
        }
    }
}

impl Drop for Live {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_message_comes_back_as_it_was_sent() {
        let look = Look { eye: Eye { position: [1.0, 2.0, 3.0], direction: [0.0, 1.0, 0.0], fovy_deg: 38.0 }, width: 8, height: 4, moving: false };
        let mut wire = Vec::new();
        send(&mut wire, &Ask::Look(look), b"pixels").unwrap();
        let (ask, payload): (Ask, _) = receive(&mut &wire[..]).unwrap();
        assert!(matches!(ask, Ask::Look(l) if l == look));
        assert_eq!(payload, b"pixels");
        assert!(receive::<Ask>(&mut &wire[..wire.len() - 1]).is_err());
    }
}
