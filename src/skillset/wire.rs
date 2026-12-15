//! The fields of a protocol-buffer message, for the answers Google gives in binary (`ListAccounts` asked with
//! `laf=b64bin`, as Chromium asks): each field's number with its value. A skill reads the fields it knows by number and
//! passes over the rest, as Chromium's own parser does.

use base64::Engine;

/// One field's value: a number for a varint, the bytes of a length-delimited field (a string, or a message of its own).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Field<'a> {
    Number(u64),
    Bytes(&'a [u8]),
}

const CUT: &str = "Google's answer was cut short.";

/// The fields of `message`, in their order. The fixed-size kinds are passed over; a message cut short, or with a field of
/// a kind no message is written in any more (a group), is an error.
pub(super) fn fields(mut message: &[u8]) -> Result<Vec<(u64, Field<'_>)>, String> {
    let mut fields = Vec::new();
    while !message.is_empty() {
        let key = varint(&mut message)?;
        let number = key >> 3;
        match key & 7 {
            0 => fields.push((number, Field::Number(varint(&mut message)?))),
            1 => message = take(message, 8)?.1,
            2 => {
                let length = usize::try_from(varint(&mut message)?).map_err(|_| CUT.to_string())?;
                let (bytes, rest) = take(message, length)?;
                fields.push((number, Field::Bytes(bytes)));
                message = rest;
            }
            5 => message = take(message, 4)?.1,
            kind => return Err(format!("Google's answer is not the message it was asked for (a field of kind {kind}).")),
        }
    }
    Ok(fields)
}

/// Text in base64 as Chromium reads Google's answers (`Base64DecodePolicy::kForgiving`): spaces, line ends and padding
/// left out; the URL-safe letters are read too.
pub(super) fn base64(text: &str) -> Result<Vec<u8>, String> {
    let clean: String = text
        .chars()
        .filter(|c| !c.is_ascii_whitespace() && *c != '=')
        .map(|c| match c {
            '-' => '+',
            '_' => '/',
            c => c,
        })
        .collect();
    base64::engine::general_purpose::STANDARD_NO_PAD.decode(clean).map_err(|_| "Google's answer is not in base64.".to_string())
}

fn varint(bytes: &mut &[u8]) -> Result<u64, String> {
    let mut value = 0u64;
    for shift in (0..64).step_by(7) {
        let (&byte, rest) = bytes.split_first().ok_or(CUT)?;
        *bytes = rest;
        value |= u64::from(byte & 0x7f) << shift;
        if byte & 0x80 == 0 {
            return Ok(value);
        }
    }
    Err(CUT.into())
}

fn take(bytes: &[u8], length: usize) -> Result<(&[u8], &[u8]), String> {
    bytes.split_at_checked(length).ok_or_else(|| CUT.to_string())
}

/// A message written as Google writes it, for the tests of the skills that read one.
#[cfg(test)]
pub(super) mod write {
    pub(in crate::skillset) fn varint(mut value: u64, out: &mut Vec<u8>) {
        while value >= 0x80 {
            out.push((value as u8 & 0x7f) | 0x80);
            value >>= 7;
        }
        out.push(value as u8);
    }

    pub(in crate::skillset) fn number(field: u64, value: u64, out: &mut Vec<u8>) {
        varint(field << 3, out);
        varint(value, out);
    }

    pub(in crate::skillset) fn bytes(field: u64, value: &[u8], out: &mut Vec<u8>) {
        varint(field << 3 | 2, out);
        varint(value.len() as u64, out);
        out.extend_from_slice(value);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_message_is_read_field_by_field_and_the_fixed_kinds_are_passed_over() {
        let mut message = Vec::new();
        write::number(9, 1, &mut message);
        write::bytes(3, "ana@example.com".as_bytes(), &mut message);
        message.extend_from_slice(&[(6 << 3) | 5, 1, 2, 3, 4]);
        write::number(14, 300, &mut message);
        assert_eq!(fields(&message).unwrap(), [(9, Field::Number(1)), (3, Field::Bytes(b"ana@example.com")), (14, Field::Number(300))]);
        assert!(fields(&message[..message.len() - 1]).unwrap_err().contains("cut short"));
        assert!(fields(&[(1 << 3) | 3]).is_err(), "a group is no message Google writes now");
    }

    #[test]
    fn base64_is_read_with_or_without_padding_and_spaces() {
        assert_eq!(base64("aGk=").unwrap(), b"hi");
        assert_eq!(base64(" aG\nk ").unwrap(), b"hi");
        assert_eq!(base64("-_8").unwrap(), [0xfb, 0xff]);
        assert!(base64("not base64!").is_err());
    }
}
