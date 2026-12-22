//! Byte buffers across the bridge. UniFFI moves a `Vec<u8>` one byte at a time each way, about a millisecond
//! per megabyte; `Bytes` keeps its format (a big-endian `i32` length, then the bytes), so the platforms still
//! see their byte type (`Data` in Swift), and copies it whole.

#[cfg(not(feature = "jni"))]
use uniffi::{FfiConverter, MetadataBuffer, RustBuffer, TypeId};

#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Bytes(pub Vec<u8>);

impl From<Vec<u8>> for Bytes {
    fn from(bytes: Vec<u8>) -> Self {
        Self(bytes)
    }
}

impl From<Bytes> for Vec<u8> {
    fn from(bytes: Bytes) -> Self {
        bytes.0
    }
}

impl AsRef<[u8]> for Bytes {
    fn as_ref(&self) -> &[u8] {
        &self.0
    }
}

impl std::ops::Deref for Bytes {
    type Target = Vec<u8>;

    fn deref(&self) -> &Vec<u8> {
        &self.0
    }
}

impl rusqlite::ToSql for Bytes {
    fn to_sql(&self) -> rusqlite::Result<rusqlite::types::ToSqlOutput<'_>> {
        self.0.to_sql()
    }
}

impl rusqlite::types::FromSql for Bytes {
    fn column_result(value: rusqlite::types::ValueRef<'_>) -> rusqlite::types::FromSqlResult<Self> {
        Vec::<u8>::column_result(value).map(Self)
    }
}

// The JNI bindings read the sources and know only UniFFI's own macros.
#[cfg(feature = "jni")]
uniffi::custom_type!(Bytes, Vec<u8>, {
    try_lift: |bytes| Ok(Bytes(bytes)),
    lower: |bytes| bytes.0,
});

// SAFETY: the buffer holds what `Vec<u8>`'s converter writes and reads.
#[cfg(not(feature = "jni"))]
unsafe impl<UT> FfiConverter<UT> for Bytes {
    type FfiType = RustBuffer;

    const TYPE_ID_META: MetadataBuffer = <Vec<u8> as TypeId<UT>>::TYPE_ID_META;

    fn lower(obj: Self) -> RustBuffer {
        let mut buffer = Vec::with_capacity(obj.0.len() + 4);
        <Self as FfiConverter<UT>>::write(obj, &mut buffer);
        RustBuffer::from_vec(buffer)
    }

    fn try_lift(buffer: RustBuffer) -> uniffi::Result<Self> {
        let vector = buffer.destroy_into_vec();
        let mut slice = vector.as_slice();
        let value = <Self as FfiConverter<UT>>::try_read(&mut slice)?;
        if !slice.is_empty() {
            uniffi::deps::anyhow::bail!("junk data left in buffer after lifting bytes");
        }
        Ok(value)
    }

    fn write(obj: Self, buffer: &mut Vec<u8>) {
        let length = i32::try_from(obj.0.len()).expect("bytes fit an i32 length");
        buffer.extend_from_slice(&length.to_be_bytes());
        buffer.extend_from_slice(&obj.0);
    }

    fn try_read(buffer: &mut &[u8]) -> uniffi::Result<Self> {
        let Some((length, rest)) = buffer.split_first_chunk::<4>() else {
            uniffi::deps::anyhow::bail!("not enough bytes for a length");
        };
        let length = usize::try_from(i32::from_be_bytes(*length))?;
        let Some((bytes, rest)) = rest.split_at_checked(length) else {
            uniffi::deps::anyhow::bail!("not enough bytes: {length} wanted, {} left", rest.len());
        };
        *buffer = rest;
        Ok(Self(bytes.to_vec()))
    }
}

#[cfg(not(feature = "jni"))]
uniffi::derive_ffi_traits!(blanket Bytes);

#[cfg(all(test, not(feature = "jni")))]
mod tests {
    use super::*;

    #[test]
    fn bytes_cross_as_a_vec_does() {
        let value = Bytes(vec![0, 1, 2, 255]);
        let mut ours = Vec::new();
        <Bytes as FfiConverter<crate::UniFfiTag>>::write(value.clone(), &mut ours);
        let mut theirs = Vec::new();
        <Vec<u8> as uniffi::Lower<crate::UniFfiTag>>::write(value.0.clone(), &mut theirs);
        assert_eq!(ours, theirs);
        let mut slice = theirs.as_slice();
        assert_eq!(<Bytes as FfiConverter<crate::UniFfiTag>>::try_read(&mut slice).unwrap(), value);
        assert!(slice.is_empty());
        let lowered = <Bytes as FfiConverter<crate::UniFfiTag>>::lower(value.clone());
        assert_eq!(<Bytes as FfiConverter<crate::UniFfiTag>>::try_lift(lowered).unwrap(), value);
        let mut short: &[u8] = &[0, 0, 0, 5, 1];
        assert!(<Bytes as FfiConverter<crate::UniFfiTag>>::try_read(&mut short).is_err());
    }
}
