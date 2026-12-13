// SPDX-License-Identifier: GPL-3.0-only
use super::HotOp;

pub(super) fn fuse_pair(first: HotOp, second: HotOp) -> Option<HotOp> {
    match (first, second) {
        (HotOp::LoadInt(a), HotOp::LoadInt(b)) => Some(HotOp::LoadIntLoadInt(a, b)),
        (HotOp::LoadInt(a), HotOp::PushInt(k)) => {
            i16::try_from(k).ok().map(|k| HotOp::LoadIntPush(a, k))
        }
        (
            HotOp::LoadRef(0),
            HotOp::GetFieldFast {
                slot,
                owner_class,
                kind,
            },
        ) => Some(HotOp::ThisGetFieldFast {
            slot,
            owner_class,
            kind,
        }),
        (HotOp::LoadRef(a), HotOp::LoadInt(b)) => Some(HotOp::LoadRefLoadInt(a, b)),
        (HotOp::LoadLong(a), HotOp::LoadLong(b)) => Some(HotOp::LoadLongLoadLong(a, b)),
        (HotOp::LoadLong(a), HotOp::StoreLong(b)) => Some(HotOp::LoadLongStoreLong(a, b)),
        (HotOp::LoadLong(a), HotOp::AddL) => Some(HotOp::LoadLongAdd(a)),
        (HotOp::LoadLong(a), HotOp::SubL) => Some(HotOp::LoadLongSub(a)),
        (HotOp::LoadLong(a), HotOp::AndL) => Some(HotOp::LoadLongAnd(a)),
        (HotOp::LoadLong(a), HotOp::OrL) => Some(HotOp::LoadLongOr(a)),
        (HotOp::LoadLong(a), HotOp::XorL) => Some(HotOp::LoadLongXor(a)),
        (HotOp::GetStaticFast { slot, owner_class }, HotOp::LoadInt(local)) => {
            Some(HotOp::GetStaticLoadInt {
                slot,
                owner_class,
                local,
            })
        }
        (HotOp::GetStaticFast { slot, owner_class }, HotOp::PushInt(k)) => {
            i16::try_from(k).ok().map(|imm| HotOp::GetStaticPush {
                slot,
                owner_class,
                imm,
            })
        }
        (HotOp::LoadInt(a), HotOp::StoreInt(b)) => Some(HotOp::LoadIntStoreInt(a, b)),
        (HotOp::PushInt(k), HotOp::StoreInt(a)) => {
            i16::try_from(k).ok().map(|k| HotOp::PushStoreInt(a, k))
        }
        (HotOp::LoadInt(a), HotOp::AddI) => Some(HotOp::LoadIntAdd(a)),
        (HotOp::LoadInt(a), HotOp::SubI) => Some(HotOp::LoadIntSub(a)),
        (HotOp::LoadInt(a), HotOp::AndI) => Some(HotOp::LoadIntAnd(a)),
        (HotOp::LoadInt(a), HotOp::OrI) => Some(HotOp::LoadIntOr(a)),
        (HotOp::LoadInt(a), HotOp::XorI) => Some(HotOp::LoadIntXor(a)),
        (HotOp::PushInt(k), HotOp::AddI) => Some(HotOp::PushAdd(k)),
        (HotOp::PushInt(k), HotOp::SubI) => Some(HotOp::PushSub(k)),
        (HotOp::PushInt(k), HotOp::AndI) => Some(HotOp::PushAnd(k)),
        (HotOp::PushInt(k), HotOp::OrI) => Some(HotOp::PushOr(k)),
        (HotOp::PushInt(k), HotOp::XorI) => Some(HotOp::PushXor(k)),
        (HotOp::PushInt(k), HotOp::ShlI) => Some(HotOp::PushShl((k as u32 & 31) as u8)),
        (HotOp::PushInt(k), HotOp::ShrI) => Some(HotOp::PushShr((k as u32 & 31) as u8)),
        (HotOp::PushInt(k), HotOp::UshrI) => Some(HotOp::PushUshr((k as u32 & 31) as u8)),
        (HotOp::PushInt(k), HotOp::ShlL) => Some(HotOp::PushShlL((k as u32 & 63) as u8)),
        (HotOp::PushInt(k), HotOp::ShrL) => Some(HotOp::PushShrL((k as u32 & 63) as u8)),
        (HotOp::PushInt(k), HotOp::UshrL) => Some(HotOp::PushUshrL((k as u32 & 63) as u8)),
        (HotOp::AddI, HotOp::StoreInt(a)) => Some(HotOp::AddStoreInt(a)),
        (HotOp::SubI, HotOp::StoreInt(a)) => Some(HotOp::SubStoreInt(a)),
        (HotOp::LoadInt(a), HotOp::I2L) => Some(HotOp::LoadIntI2L(a)),
        (HotOp::LoadInt(a), HotOp::ZeroBrEq(t)) => {
            u16::try_from(t).ok().map(|t| HotOp::LoadIntZeroBrEq(a, t))
        }
        (HotOp::LoadInt(a), HotOp::ZeroBrNe(t)) => {
            u16::try_from(t).ok().map(|t| HotOp::LoadIntZeroBrNe(a, t))
        }
        (HotOp::LoadInt(a), HotOp::CmpBrLt(t)) => {
            u16::try_from(t).ok().map(|t| HotOp::LoadIntCmpBrLt(a, t))
        }
        (HotOp::LoadInt(a), HotOp::CmpBrGe(t)) => {
            u16::try_from(t).ok().map(|t| HotOp::LoadIntCmpBrGe(a, t))
        }
        (HotOp::LoadInt(a), HotOp::CmpBrEq(t)) => {
            u16::try_from(t).ok().map(|t| HotOp::LoadIntCmpBrEq(a, t))
        }
        (HotOp::LoadInt(a), HotOp::CmpBrNe(t)) => {
            u16::try_from(t).ok().map(|t| HotOp::LoadIntCmpBrNe(a, t))
        }
        (HotOp::Inc(local, delta), HotOp::Goto(t)) => {
            match (i8::try_from(delta), u16::try_from(t)) {
                (Ok(delta), Ok(target)) => Some(HotOp::IncGoto {
                    local,
                    delta,
                    target,
                }),
                _ => None,
            }
        }
        _ => None,
    }
}
