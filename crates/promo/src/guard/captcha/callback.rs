use super::{Handle, Problem, Round};

const PREFIX: &str = "g1:";
const HEX: &[u8; 16] = b"0123456789abcdef";

/// An opaque round ID and a choice index. Neither the answer nor the user ID
/// is carried in callback_data. The durable server lookup binds both.
pub fn encode(round: Round, choice: u8) -> Result<String, Problem> {
    if round.handle.0 == [0; 16] || choice >= round.choices || choice >= 6 {
        return Err(Problem::InvalidCallback);
    }
    let mut result = String::with_capacity(37);
    result.push_str(PREFIX);
    for b in round.handle.0 {
        result.push(char::from(HEX[usize::from(b >> 4)]));
        result.push(char::from(HEX[usize::from(b & 15)]));
    }
    result.push(':');
    result.push(char::from(b'0' + choice));
    Ok(result)
}

pub fn decode(value: &str) -> Result<(Handle, u8), Problem> {
    let bytes = value.as_bytes();
    if bytes.len() != 37 || !value.starts_with(PREFIX) || bytes[35] != b':' {
        return Err(Problem::InvalidCallback);
    }
    let mut handle = [0; 16];
    for (index, pair) in bytes[3..35].chunks_exact(2).enumerate() {
        let digit = |b| HEX.iter().position(|&x| x == b).map(|x| x as u8);
        let hi = digit(pair[0]).ok_or(Problem::InvalidCallback)?;
        let lo = digit(pair[1]).ok_or(Problem::InvalidCallback)?;
        handle[index] = (hi << 4) | lo;
    }
    let choice = bytes[36]
        .checked_sub(b'0')
        .ok_or(Problem::InvalidCallback)?;
    if handle == [0; 16] || choice >= 6 {
        return Err(Problem::InvalidCallback);
    }
    Ok((Handle(handle), choice))
}
