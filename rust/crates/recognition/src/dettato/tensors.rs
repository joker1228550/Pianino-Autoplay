//! Bounded SafeTensors reader for the pinned Dettato model pairs.
//! No dependencies, execution, native casts, network or file access.
//! Tensor slices borrow exactly the bytes that passed the asset SHA gate.
use crate::{CANCELLED, check};
use pianino_midi::legacy::JsonReader;
use std::{
    collections::BTreeMap,
    ops::Range,
    sync::atomic::{AtomicBool, Ordering},
};

const BAD: &str = "Некорректный контейнер весов Dettato";
const MAX_HEADER: usize = 1024 * 1024;
const MAX_FILE: usize = 64 * 1024 * 1024;
const MAX_RANK: usize = 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dtype {
    Bool,
    U8,
    I8,
    U16,
    I16,
    F16,
    Bf16,
    U32,
    I32,
    F32,
    U64,
    I64,
    F64,
}

impl Dtype {
    fn parse(s: &str) -> Result<Self, &'static str> {
        Ok(match s {
            "BOOL" => Self::Bool,
            "U8" => Self::U8,
            "I8" => Self::I8,
            "U16" => Self::U16,
            "I16" => Self::I16,
            "F16" => Self::F16,
            "BF16" => Self::Bf16,
            "U32" => Self::U32,
            "I32" => Self::I32,
            "F32" => Self::F32,
            "U64" => Self::U64,
            "I64" => Self::I64,
            "F64" => Self::F64,
            _ => return Err(BAD),
        })
    }

    fn size(self) -> usize {
        match self {
            Self::Bool | Self::U8 | Self::I8 => 1,
            Self::U16 | Self::I16 | Self::F16 | Self::Bf16 => 2,
            Self::U32 | Self::I32 | Self::F32 => 4,
            Self::U64 | Self::I64 | Self::F64 => 8,
        }
    }
}

#[derive(Debug)]
struct Tensor {
    dtype: Dtype,
    shape: Vec<usize>,
    range: Range<usize>,
}

#[derive(Debug)]
pub struct Index<'a> {
    data: &'a [u8],
    entries: BTreeMap<String, Tensor>,
}

fn integer(r: &mut JsonReader<'_>) -> Result<usize, &'static str> {
    r.number()?.parse::<usize>().map_err(|_| BAD)
}

impl<'a> Index<'a> {
    pub fn parse(bytes: &'a [u8], cancel: &AtomicBool) -> Result<Self, String> {
        check(cancel)?;
        if !(8..=MAX_FILE).contains(&bytes.len()) {
            return Err(BAD.into());
        }
        let len =
            usize::try_from(u64::from_le_bytes(bytes[..8].try_into().unwrap())).map_err(|_| BAD)?;
        if len == 0 || len > MAX_HEADER {
            return Err(BAD.into());
        }
        let header = bytes.get(8..8 + len).ok_or(BAD)?;
        let data = &bytes[8 + len..];
        if header.first() != Some(&b'{') {
            return Err(BAD.into());
        }
        let mut reader = JsonReader::new(std::str::from_utf8(header).map_err(|_| BAD)?);
        let mut entries = BTreeMap::new();
        reader.object(&[], |r, name| {
            if cancel.load(Ordering::Acquire) {
                return Err(CANCELLED);
            }
            if name == "__metadata__" {
                return r.object(&[], |r, _| r.string().map(drop));
            }
            if name.is_empty() || name.len() > 512 || name.chars().any(char::is_control) {
                return Err(BAD);
            }
            let mut dtype = None;
            let mut shape = Vec::new();
            let mut offsets = Vec::new();
            r.object(&["dtype", "shape", "data_offsets"], |r, key| {
                match key {
                    "dtype" => dtype = Some(Dtype::parse(&r.string()?)?),
                    "shape" => r.array(|r| {
                        if shape.len() == MAX_RANK {
                            return Err(BAD);
                        }
                        let dim = integer(r)?;
                        if dim > MAX_FILE {
                            return Err(BAD);
                        }
                        shape.push(dim);
                        Ok(())
                    })?,
                    "data_offsets" => r.array(|r| {
                        if offsets.len() == 2 {
                            return Err(BAD);
                        }
                        offsets.push(integer(r)?);
                        Ok(())
                    })?,
                    _ => return Err(BAD),
                }
                Ok(())
            })?;
            let dtype = dtype.ok_or(BAD)?;
            let [start, end] = offsets.as_slice() else {
                return Err(BAD);
            };
            let count = shape
                .iter()
                .try_fold(1usize, |n, &d| n.checked_mul(d))
                .ok_or(BAD)?;
            if count.checked_mul(dtype.size()) != end.checked_sub(*start)
                || *end > data.len()
                || start > end
            {
                return Err(BAD);
            }
            entries.insert(
                name.to_owned(),
                Tensor {
                    dtype,
                    shape,
                    range: *start..*end,
                },
            );
            Ok(())
        })?;
        reader.finish()?;
        if entries.is_empty() {
            return Err(BAD.into());
        }
        // Every byte belongs to one tensor. Sort offsets, not JSON names.
        // Empty tensors may lie on boundaries, but never inside a tensor.
        let mut ranges: Vec<_> = entries.values().map(|t| &t.range).collect();
        ranges.sort_unstable_by_key(|r| (r.start, r.end));
        let mut end = 0;
        for range in ranges {
            check(cancel)?;
            if range.start != end {
                return Err(BAD.into());
            }
            end = range.end;
        }
        if end != data.len() {
            return Err(BAD.into());
        }
        Ok(Self { data, entries })
    }

    pub fn tensor_count(&self) -> usize {
        self.entries.len()
    }

    pub fn data_bytes(&self) -> usize {
        self.data.len()
    }

    /// Shape and dtype must match the graph's explicit requirements.
    /// No implicit casting, transposing, reshaping or zero filling.
    pub fn tensor(&self, name: &str, dtype: Dtype, shape: &[usize]) -> Result<&'a [u8], String> {
        let t = self.entries.get(name).ok_or(BAD)?;
        if t.dtype != dtype || t.shape != shape {
            return Err(BAD.into());
        }
        Ok(&self.data[t.range.clone()])
    }

    pub fn f32_values(
        &self,
        name: &str,
        shape: &[usize],
        cancel: &AtomicBool,
    ) -> Result<Vec<f32>, String> {
        check(cancel)?;
        let bytes = self.tensor(name, Dtype::F32, shape)?;
        let mut result = Vec::new();
        result
            .try_reserve_exact(bytes.len() / 4)
            .map_err(|_| "Недостаточно памяти для Dettato")?;
        for block in bytes.chunks(64 * 1024) {
            check(cancel)?;
            for cell in block.chunks_exact(4) {
                let value = f32::from_le_bytes(cell.try_into().unwrap());
                if !value.is_finite() {
                    return Err(BAD.into());
                }
                result.push(value);
            }
        }
        check(cancel)?;
        Ok(result)
    }

    pub fn i64_scalar(&self, name: &str) -> Result<i64, String> {
        let bytes = self.tensor(name, Dtype::I64, &[])?;
        Ok(i64::from_le_bytes(bytes.try_into().unwrap()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(header: &str, data: &[u8]) -> Vec<u8> {
        let mut bytes = (header.len() as u64).to_le_bytes().to_vec();
        bytes.extend_from_slice(header.as_bytes());
        bytes.extend_from_slice(data);
        bytes
    }

    #[test]
    fn exact_named_shapes_and_little_endian_values() {
        let mut data = 1.25f32.to_le_bytes().to_vec();
        data.extend_from_slice(&(-0.5f32).to_le_bytes());
        data.extend_from_slice(&17i64.to_le_bytes());
        let bytes = file(
            r#"{"counter":{"dtype":"I64","shape":[],"data_offsets":[8,16]},"__metadata__":{"format":"pt"},"empty":{"dtype":"F32","shape":[0],"data_offsets":[8,8]},"weight":{"dtype":"F32","shape":[1,2],"data_offsets":[0,8]}}   "#,
            &data,
        );
        let cancel = AtomicBool::new(false);
        let index = Index::parse(&bytes, &cancel).unwrap();
        assert_eq!(index.tensor_count(), 3);
        assert_eq!(index.data_bytes(), 16);
        assert_eq!(
            index.f32_values("weight", &[1, 2], &cancel).unwrap(),
            [1.25, -0.5]
        );
        assert_eq!(index.i64_scalar("counter").unwrap(), 17);
        assert!(index.tensor("weight", Dtype::F32, &[2]).is_err());
        assert!(index.tensor("weight", Dtype::I64, &[1, 2]).is_err());
        assert!(index.tensor("missing", Dtype::F32, &[1, 2]).is_err());
        assert!(index.tensor("empty", Dtype::F32, &[0]).unwrap().is_empty());
    }

    #[test]
    fn malformed_headers_overlaps_gaps_and_duplicate_fields_are_refused() {
        let cancel = AtomicBool::new(false);
        for header in [
            r#"{}"#,
            r#"{"a":{"dtype":"F32","shape":[1],"data_offsets":[0,4]}}"#,
            r#"{"a":{"dtype":"F32","shape":[2],"data_offsets":[4,8]}}"#,
            r#"{"a":{"dtype":"F32","shape":[2],"data_offsets":[8,0]}}"#,
            r#"{"a":{"dtype":"F32","shape":[1],"data_offsets":[0,4]},"b":{"dtype":"F32","shape":[1],"data_offsets":[0,4]}}"#,
            r#"{"a":{"dtype":"F32","shape":[1],"data_offsets":[4,8]}}"#,
            r#"{"a":{"dtype":"F32","dtype":"F32","shape":[2],"data_offsets":[0,8]}}"#,
            r#"{"a":{"dtype":"F32","shape":[2],"data_offsets":[0,8]},"a":{"dtype":"F32","shape":[2],"data_offsets":[0,8]}}"#,
            r#"{"a":{"dtype":"F32","shape":[1e0,2],"data_offsets":[0,8]}}"#,
            r#"{"a":{"dtype":"F32","shape":[2],"data_offsets":[0,8,8]}}"#,
            r#"{"a":{"dtype":"F32","shape":[2],"data_offsets":[0,8],"extra":0}}"#,
            r#"{"a":{"dtype":"F32","shape":[-1],"data_offsets":[0,8]}}"#,
            r#"{"a":{"dtype":"F32","shape":[67108864,67108864,67108864],"data_offsets":[0,8]}}"#,
            r#"{"a":{"dtype":"F32","shape":[1,1,1,1,1,1,1,1,2],"data_offsets":[0,8]}}"#,
            r#"{"a":{"dtype":"F8","shape":[8],"data_offsets":[0,8]}}"#,
            r#"{"a":{"dtype":"F32","shape":[2],"data_offsets":[0,8]},"__metadata__":{"invalid":42}}"#,
            r#"{"a":{"dtype":"F32","shape":[2],"data_offsets":[0,8]}}garbage"#,
        ] {
            assert!(
                Index::parse(&file(header, &[0; 8]), &cancel).is_err(),
                "{header}"
            );
        }
        assert!(Index::parse(&u64::MAX.to_le_bytes(), &cancel).is_err());
        assert!(Index::parse(&[0; 7], &cancel).is_err());
    }

    #[test]
    fn cancellation_and_nonfinite_values_never_return_graph_weights() {
        let bytes = file(
            r#"{"weight":{"dtype":"F32","shape":[1],"data_offsets":[0,4]}}"#,
            &f32::NAN.to_le_bytes(),
        );
        let cancel = AtomicBool::new(false);
        let index = Index::parse(&bytes, &cancel).unwrap();
        assert!(index.f32_values("weight", &[1], &cancel).is_err());
        cancel.store(true, Ordering::Release);
        assert_eq!(Index::parse(&bytes, &cancel).unwrap_err(), CANCELLED);
        assert_eq!(
            index.f32_values("weight", &[1], &cancel).unwrap_err(),
            CANCELLED
        );
    }
}
