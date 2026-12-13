// SPDX-License-Identifier: GPL-3.0-only
use super::{AudioDecodeError, BitReader, OtaInstruction};
use OtaInstruction::*;

pub(super) fn read(
    reader: &mut BitReader<'_>,
    count: usize,
    final_basic: bool,
    single: bool,
) -> Result<Vec<OtaInstruction>, AudioDecodeError> {
    // A single Basic Song pattern can have two stray zero bits before its
    // initial scale. 000 is never a legal first instruction here.
    let mut probe = *reader;
    let padded_scale = final_basic && single && probe.read_bits(5) == Some(0b00_010);
    if padded_scale {
        reader.skip_bits(2).ok_or(AudioDecodeError::Invalid)?;
    }

    // The pattern specifier is one octet, bounding both allocation and work.
    let mut instructions = Vec::new();
    instructions
        .try_reserve_exact(count)
        .map_err(|_| AudioDecodeError::AllocationFailed)?;
    let mut has_marker = false;
    for _ in 0..count {
        let start = reader.bit_pos;
        let id = reader.read_bits(3).ok_or(AudioDecodeError::Invalid)?;
        let instruction = match id {
            // Some Basic Songs overstate the final instruction count. Never
            // consume a partial ID or combine this with another extension.
            0 if final_basic
                && !padded_scale
                && !has_marker
                && matches!(
                    instructions.last(),
                    Some(Note {
                        pitch: 1..=12,
                        duration: 0..=5,
                        ..
                    })
                )
                && reader.at_zero_padding_before_end(start) =>
            {
                break
            }
            1 => Note {
                pitch: reader.field(4)?,
                duration: reader.field(3)?,
                specifier: reader.field(2)?,
            },
            2 => Scale(reader.field(2)?),
            3 => Style(reader.field(2)?),
            4 => Tempo(reader.field(5)?),
            5 => Volume(reader.field(4)?),
            7 if final_basic && single && !padded_scale && reader.field(2)? == 3 => {
                has_marker = true;
                KeepSettings
            }
            _ => return Err(AudioDecodeError::Invalid),
        };
        instructions.push(instruction);
    }
    if (padded_scale || has_marker) && !reader.at_zero_padding_before_end(reader.bit_pos) {
        return Err(AudioDecodeError::Invalid);
    }
    if padded_scale
        && (!matches!(instructions.last(), Some(Note { pitch: 1..=12, .. }))
            || instructions.iter().any(|inst| {
                matches!(
                    inst,
                    Note { pitch: 13.., .. } | Note { duration: 6.., .. } | Style(3)
                )
            }))
    {
        return Err(AudioDecodeError::Invalid);
    }
    if has_marker && !paired_controls(&instructions) {
        return Err(AudioDecodeError::Invalid);
    }
    Ok(instructions)
}

// Several effects have exactly one tempo followed by 17-bit control/note
// pairs. In that layout 11111 occupies a whole control field between notes.
// It has no specified scale, so retain the previous settings. This is an
// inference, not a general interpretation of reserved instruction ID 7.
fn paired_controls(instructions: &[OtaInstruction]) -> bool {
    let [Tempo(_), rest @ ..] = instructions else {
        return false;
    };
    let (pairs, tail) = rest.as_chunks::<2>();
    tail.is_empty()
        && pairs.iter().enumerate().all(|(index, [control, note])| {
            let valid_control = match control {
                Scale(_) => true,
                Style(3) => index == 0,
                KeepSettings => index > 0,
                _ => false,
            };
            valid_control
                && matches!(
                    note,
                    Note {
                        pitch: 1..=12,
                        duration: 0..=5,
                        ..
                    }
                )
        })
}
