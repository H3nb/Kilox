// SPDX-License-Identifier: GPL-3.0-only
//! Decode switch payloads into immutable, validated branch destinations.

use super::{error, operand, PrepareError, PrepareErrorKind};

#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::execution) struct SwitchProgram {
    default: usize,
    cases: Vec<(i32, usize)>,
}

impl SwitchProgram {
    pub(super) fn decode(
        bytes: &[u8],
        at: usize,
        opcode: u8,
    ) -> Result<(Self, usize), PrepareError> {
        let mut cursor = at + 1;
        while !cursor.is_multiple_of(4) {
            // Bounds-check alignment padding; tolerate non-zero padding bytes
            // emitted by legacy J2ME bytecode obfuscators (matches HotSpot/CLDC RI).
            let _ = operand(bytes, at, cursor)?;
            cursor += 1;
        }
        let default = target(bytes, at, read_i32(bytes, at, &mut cursor)?)?;
        let first = read_i32(bytes, at, &mut cursor)?;
        let (low, count, stride) = if opcode == 0xaa {
            let high = read_i32(bytes, at, &mut cursor)?;
            if high < first {
                return Err(error(at, PrepareErrorKind::InvalidSwitch));
            }
            (first, i64::from(high) - i64::from(first) + 1, 4)
        } else {
            if first < 0 {
                return Err(error(at, PrepareErrorKind::InvalidSwitch));
            }
            (0, i64::from(first), 8)
        };
        if count > ((bytes.len() - cursor) / stride) as i64 {
            return Err(error(at, PrepareErrorKind::TruncatedOperand));
        }
        let mut cases = Vec::new();
        cases
            .try_reserve_exact(count as usize)
            .map_err(|_| error(at, PrepareErrorKind::AllocationFailed))?;
        for index in 0..count {
            let key = if opcode == 0xaa {
                (i64::from(low) + index) as i32
            } else {
                read_i32(bytes, at, &mut cursor)?
            };
            if cases.last().is_some_and(|(previous, _)| key <= *previous) {
                return Err(error(at, PrepareErrorKind::InvalidSwitch));
            }
            let destination = target(bytes, at, read_i32(bytes, at, &mut cursor)?)?;
            cases.push((key, destination));
        }
        Ok((Self { default, cases }, cursor))
    }

    pub(super) fn resolve_targets(
        &mut self,
        pc_to_index: &[Option<usize>],
        at: usize,
    ) -> Result<(), PrepareError> {
        for target in std::iter::once(&mut self.default)
            .chain(self.cases.iter_mut().map(|(_, target)| target))
        {
            *target = pc_to_index
                .get(*target)
                .copied()
                .flatten()
                .ok_or_else(|| error(at, PrepareErrorKind::InvalidBranchTarget))?;
        }
        Ok(())
    }

    pub(super) fn targets(&self) -> impl Iterator<Item = usize> + '_ {
        std::iter::once(self.default).chain(self.cases.iter().map(|(_, target)| *target))
    }

    pub(super) fn destination(&self, key: i32) -> usize {
        self.cases
            .binary_search_by_key(&key, |(key, _)| *key)
            .map(|index| self.cases[index].1)
            .unwrap_or(self.default)
    }
}

fn read_i32(bytes: &[u8], at: usize, cursor: &mut usize) -> Result<i32, PrepareError> {
    let value = bytes
        .get(*cursor..)
        .and_then(|bytes| bytes.first_chunk::<4>())
        .ok_or_else(|| error(at, PrepareErrorKind::TruncatedOperand))?;
    *cursor += 4;
    Ok(i32::from_be_bytes(*value))
}

fn target(bytes: &[u8], at: usize, offset: i32) -> Result<usize, PrepareError> {
    usize::try_from(at as i64 + i64::from(offset))
        .ok()
        .filter(|target| *target < bytes.len())
        .ok_or_else(|| error(at, PrepareErrorKind::InvalidBranchTarget))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn encoded(at: usize, opcode: u8, keys: &[i32]) -> (Vec<u8>, usize, usize) {
        let mut bytes = vec![0; at];
        bytes.push(opcode);
        while !bytes.len().is_multiple_of(4) {
            bytes.push(0);
        }
        let header = bytes.len();
        bytes.extend(0i32.to_be_bytes());
        if opcode == 0xaa {
            bytes.extend(keys[0].to_be_bytes());
            bytes.extend(keys.last().unwrap().to_be_bytes());
        } else {
            bytes.extend((keys.len() as i32).to_be_bytes());
        }
        let mut offsets = Vec::new();
        for key in keys {
            if opcode == 0xab {
                bytes.extend(key.to_be_bytes());
            }
            offsets.push(bytes.len());
            bytes.extend(0i32.to_be_bytes());
        }
        let body = bytes.len();
        for _ in 0..=keys.len() {
            bytes.extend([0x03, 0xac]);
        }
        let default = (body + keys.len() * 2 - at) as i32;
        bytes[header..header + 4].copy_from_slice(&default.to_be_bytes());
        for (index, offset) in offsets.into_iter().enumerate() {
            let target = (body + index * 2 - at) as i32;
            bytes[offset..offset + 4].copy_from_slice(&target.to_be_bytes());
        }
        (bytes, header, body)
    }

    #[test]
    fn aligned_signed_keys_and_empty_lookup_keep_exact_destinations() {
        for at in 0..4 {
            for (opcode, keys) in [
                (0xaa, &[-1, 0, 1][..]),
                (0xaa, &[i32::MAX][..]),
                (0xab, &[i32::MIN, -1, i32::MAX][..]),
                (0xab, &[][..]),
            ] {
                let (bytes, _, body) = encoded(at, opcode, keys);
                let (table, end) = SwitchProgram::decode(&bytes, at, opcode).unwrap();
                assert_eq!(end, body);
                for (index, key) in keys.iter().enumerate() {
                    assert_eq!(table.destination(*key), body + index * 2);
                }
                assert_eq!(table.destination(42), body + keys.len() * 2);
            }
        }
    }

    #[test]
    fn malformed_switch_operands_and_counts_fail_without_allocation_from_counts() {
        for opcode in [0xaa, 0xab] {
            let (bytes, header, body) = encoded(0, opcode, &[-1, 0, 1]);
            for length in 1..body {
                assert!(SwitchProgram::decode(&bytes[..length], 0, opcode).is_err());
            }
            // Non-zero alignment padding bytes are tolerated for legacy J2ME obfuscator compatibility.
            let mut padding = bytes.clone();
            padding[1] = 1;
            assert!(SwitchProgram::decode(&padding, 0, opcode).is_ok());
            for value in [i32::MIN, i32::MAX] {
                let mut offset = bytes.clone();
                offset[header..header + 4].copy_from_slice(&value.to_be_bytes());
                assert_eq!(
                    SwitchProgram::decode(&offset, 0, opcode).unwrap_err().kind,
                    PrepareErrorKind::InvalidBranchTarget
                );
            }
        }
        let (mut dense, header, _) = encoded(0, 0xaa, &[-1, 0, 1]);
        dense[header + 8..header + 12].copy_from_slice(&(-2i32).to_be_bytes());
        assert_eq!(
            SwitchProgram::decode(&dense, 0, 0xaa).unwrap_err().kind,
            PrepareErrorKind::InvalidSwitch
        );
        dense[header + 4..header + 8].copy_from_slice(&i32::MIN.to_be_bytes());
        dense[header + 8..header + 12].copy_from_slice(&i32::MAX.to_be_bytes());
        assert_eq!(
            SwitchProgram::decode(&dense, 0, 0xaa).unwrap_err().kind,
            PrepareErrorKind::TruncatedOperand
        );
        for count in [-1i32, i32::MAX] {
            let (mut lookup, header, _) = encoded(0, 0xab, &[-1, 0, 1]);
            lookup[header + 4..header + 8].copy_from_slice(&count.to_be_bytes());
            assert!(SwitchProgram::decode(&lookup, 0, 0xab).is_err());
        }
        for key in [-2i32, -1] {
            let (mut lookup, header, _) = encoded(0, 0xab, &[-1, 0, 1]);
            lookup[header + 16..header + 20].copy_from_slice(&key.to_be_bytes());
            assert_eq!(
                SwitchProgram::decode(&lookup, 0, 0xab).unwrap_err().kind,
                PrepareErrorKind::InvalidSwitch
            );
        }
    }

    #[test]
    fn every_switch_destination_must_resolve_to_an_instruction_boundary() {
        for opcode in [0xaa, 0xab] {
            let (bytes, header, body) = encoded(0, opcode, &[-1, 0, 1]);
            let mut boundaries = vec![None; bytes.len()];
            boundaries[0] = Some(0);
            for (index, boundary) in boundaries[body..].iter_mut().enumerate() {
                *boundary = Some(index + 1);
            }
            let mut table = SwitchProgram::decode(&bytes, 0, opcode).unwrap().0;
            table.resolve_targets(&boundaries, 0).unwrap();
            assert_eq!(table.destination(-1), 1);
            assert_eq!(table.destination(0), 3);
            assert_eq!(table.destination(1), 5);
            assert_eq!(table.destination(42), 7);
            let first_case = header + 12;
            for offset in [header, first_case] {
                let mut invalid = bytes.clone();
                invalid[offset..offset + 4].copy_from_slice(&1i32.to_be_bytes());
                let mut table = SwitchProgram::decode(&invalid, 0, opcode).unwrap().0;
                assert_eq!(
                    table.resolve_targets(&boundaries, 0).unwrap_err().kind,
                    PrepareErrorKind::InvalidBranchTarget
                );
            }
        }
    }
}
