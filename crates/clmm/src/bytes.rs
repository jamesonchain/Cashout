//! Little endian field reads at fixed offsets, as Borsh and zero copy accounts store them.

/// Why an account could not be decoded.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DecodeError {
    /// The account is shorter than the field being read.
    TooShort { needed: usize, len: usize },
    /// The first eight bytes are not the expected Anchor discriminator.
    WrongDiscriminator,
    /// A value is outside what the program allows.
    Invalid(&'static str),
}

impl std::fmt::Display for DecodeError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::TooShort { needed, len } => {
                write!(formatter, "account has {len} bytes, needs {needed}")
            }
            Self::WrongDiscriminator => write!(formatter, "account discriminator does not match"),
            Self::Invalid(what) => write!(formatter, "invalid {what}"),
        }
    }
}

impl std::error::Error for DecodeError {}

fn take<const N: usize>(data: &[u8], offset: usize) -> Result<[u8; N], DecodeError> {
    let end = offset + N;
    data.get(offset..end)
        .and_then(|slice| slice.try_into().ok())
        .ok_or(DecodeError::TooShort {
            needed: end,
            len: data.len(),
        })
}

pub fn u8_at(data: &[u8], offset: usize) -> Result<u8, DecodeError> {
    Ok(take::<1>(data, offset)?[0])
}
pub fn u16_at(data: &[u8], offset: usize) -> Result<u16, DecodeError> {
    take(data, offset).map(u16::from_le_bytes)
}
pub fn u32_at(data: &[u8], offset: usize) -> Result<u32, DecodeError> {
    take(data, offset).map(u32::from_le_bytes)
}
pub fn i32_at(data: &[u8], offset: usize) -> Result<i32, DecodeError> {
    take(data, offset).map(i32::from_le_bytes)
}
pub fn i64_at(data: &[u8], offset: usize) -> Result<i64, DecodeError> {
    take(data, offset).map(i64::from_le_bytes)
}
pub fn u64_at(data: &[u8], offset: usize) -> Result<u64, DecodeError> {
    take(data, offset).map(u64::from_le_bytes)
}
pub fn u128_at(data: &[u8], offset: usize) -> Result<u128, DecodeError> {
    take(data, offset).map(u128::from_le_bytes)
}
pub fn i128_at(data: &[u8], offset: usize) -> Result<i128, DecodeError> {
    take(data, offset).map(i128::from_le_bytes)
}
/// A 32 byte public key, as raw bytes.
pub fn key_at(data: &[u8], offset: usize) -> Result<[u8; 32], DecodeError> {
    take(data, offset)
}

/// Checks the eight byte Anchor discriminator at the start of an account.
pub fn expect_discriminator(data: &[u8], expected: [u8; 8]) -> Result<(), DecodeError> {
    if take::<8>(data, 0)? == expected {
        Ok(())
    } else {
        Err(DecodeError::WrongDiscriminator)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_little_endian_fields_and_refuses_short_data() {
        let mut data = vec![0_u8; 40];
        data[0..2].copy_from_slice(&513_u16.to_le_bytes());
        data[2..6].copy_from_slice(&(-7_i32).to_le_bytes());
        data[6..22].copy_from_slice(&(-(1_i128 << 70)).to_le_bytes());
        data[22..38].copy_from_slice(&(1_u128 << 100).to_le_bytes());
        assert_eq!(u16_at(&data, 0), Ok(513));
        assert_eq!(i32_at(&data, 2), Ok(-7));
        assert_eq!(i128_at(&data, 6), Ok(-(1_i128 << 70)));
        assert_eq!(u128_at(&data, 22), Ok(1_u128 << 100));
        assert_eq!(
            u64_at(&data, 36),
            Err(DecodeError::TooShort {
                needed: 44,
                len: 40
            })
        );
        assert_eq!(
            expect_discriminator(&data, [1; 8]),
            Err(DecodeError::WrongDiscriminator)
        );
    }
}
