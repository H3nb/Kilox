// SPDX-License-Identifier: GPL-3.0-only
//! Search continuations keep the cursor and compared object in guest frames.

use super::*;

const KEY: usize = 1;
const CURSOR: usize = 2;
const CANDIDATE: usize = 3;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Search {
    Contains,
    Index,
    IndexFrom,
    Last,
    LastFrom,
    Remove,
}

impl Search {
    pub(super) const ALL: [Self; 6] = [
        Self::Contains,
        Self::Index,
        Self::IndexFrom,
        Self::Last,
        Self::LastFrom,
        Self::Remove,
    ];

    pub(super) fn signature(self) -> (&'static [u8], &'static [u8]) {
        match self {
            Self::Contains => (b"contains", b"(Ljava/lang/Object;)Z"),
            Self::Index => (b"indexOf", b"(Ljava/lang/Object;)I"),
            Self::IndexFrom => (b"indexOf", b"(Ljava/lang/Object;I)I"),
            Self::Last => (b"lastIndexOf", b"(Ljava/lang/Object;)I"),
            Self::LastFrom => (b"lastIndexOf", b"(Ljava/lang/Object;I)I"),
            Self::Remove => (b"removeElement", b"(Ljava/lang/Object;)Z"),
        }
    }

    pub(super) fn resolve(name: &[u8], descriptor: &[u8]) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|call| call.signature() == (name, descriptor))
    }

    pub(super) fn build(
        self,
        declaration: MethodDeclaration,
        parameters: Vec<ValueType>,
        queue: &mut BundleMethodQueue<'_, '_>,
        pc: usize,
    ) -> Result<MethodProgram, PrepareError> {
        let class = queue.environment.class(CLASS).expect("registered Vector");
        let count = class.declared_fields[COUNT];
        let data = class.declared_fields[DATA];
        let compare = byte_io::virtual_site(
            queue,
            ClassId::Object,
            b"equals",
            b"(Ljava/lang/Object;)Z",
            pc,
        )?;
        let length = [Op::LoadReference(0), Op::GetField(count, CLASS)];
        let load_candidate = [
            Op::LoadReference(0),
            Op::GetField(data, CLASS),
            Op::LoadInt(CURSOR),
            Op::ArrayLoad(ArrayKind::Reference),
        ];
        let reverse = matches!(self, Self::Last | Self::LastFrom);
        let mut ops = vec![Op::LoadReference(0), Op::MonitorEnter];
        match self {
            Self::LastFrom => {
                let constructor = ensure_runtime_exception_constructor(
                    queue,
                    ClassId::IndexOutOfBoundsException,
                    pc,
                )?;
                ops.push(Op::LoadInt(CURSOR));
                ops.extend(length);
                let valid = ops.len() + 5;
                ops.extend([
                    Op::CompareBranch(Comparison::Less, valid),
                    Op::AllocateObject(ClassId::IndexOutOfBoundsException),
                    Op::Duplicate,
                    Op::Call(constructor),
                    Op::Throw,
                ]);
            }
            Self::Last => {
                ops.extend(length);
                ops.extend([Op::Push(1), Op::Subtract, Op::StoreInt(CURSOR)]);
            }
            Self::IndexFrom => {}
            _ => ops.extend([Op::Push(0), Op::StoreInt(CURSOR)]),
        }

        let start = ops.len();
        let mut misses = Vec::new();
        if reverse {
            ops.push(Op::LoadInt(CURSOR));
            misses.push(ops.len());
            ops.push(Op::ZeroBranch(Comparison::Less, 0));
        }
        ops.push(Op::LoadInt(CURSOR));
        ops.extend(length);
        misses.push(ops.len());
        ops.push(Op::CompareBranch(Comparison::GreaterOrEqual, 0));
        ops.extend(load_candidate);
        ops.extend([Op::StoreReference(CANDIDATE), Op::LoadReference(KEY)]);
        let null_key = ops.len();
        ops.push(Op::NullBranch(true, 0));

        ops.extend([
            Op::LoadReference(KEY),
            Op::LoadReference(CANDIDATE),
            Op::CallInstance(compare),
        ]);
        let not_equal = ops.len();
        ops.push(Op::ZeroBranch(Comparison::Equal, 0));

        // A guest override can reenter Vector and change the element at the cursor.
        // Check that the match still names the same reference before using its index.
        ops.push(Op::LoadInt(CURSOR));
        ops.extend(length);
        misses.push(ops.len());
        ops.push(Op::CompareBranch(Comparison::GreaterOrEqual, 0));
        ops.extend(load_candidate);
        ops.extend([
            Op::LoadReference(CANDIDATE),
            Op::ReferenceCompareBranch(Comparison::NotEqual, start),
        ]);
        let found_after_dispatch = ops.len();
        ops.push(Op::Goto(0));

        let compare_null = ops.len();
        patch_target(&mut ops, null_key, compare_null);
        ops.push(Op::LoadReference(CANDIDATE));
        let nonnull_candidate = ops.len();
        ops.push(Op::NullBranch(false, 0));

        let found = ops.len();
        patch_target(&mut ops, found_after_dispatch, found);
        if self == Self::Remove {
            ops.extend([
                Op::LoadInt(CURSOR),
                Op::StoreInt(KEY),
                Op::Vector(Call::Remove),
            ]);
        }
        let yields_index = !matches!(self, Self::Contains | Self::Remove);
        ops.push(if yields_index {
            Op::LoadInt(CURSOR)
        } else {
            Op::Push(1)
        });
        let found_result = ops.len();
        ops.push(Op::Goto(0));

        let advance = ops.len();
        patch_target(&mut ops, not_equal, advance);
        patch_target(&mut ops, nonnull_candidate, advance);
        ops.extend([
            Op::Increment(CURSOR, if reverse { -1 } else { 1 }),
            Op::Goto(start),
        ]);
        let not_found = ops.len();
        for branch in misses {
            patch_target(&mut ops, branch, not_found);
        }
        ops.push(Op::Push(if yields_index { -1 } else { 0 }));
        let done = ops.len();
        patch_target(&mut ops, found_result, done);
        Ok(synchronized_method(
            CLASS,
            declaration,
            parameters,
            ReturnType::Int,
            ops,
            CANDIDATE + 1,
            2,
        ))
    }
}

fn patch_target(ops: &mut [Op], at: usize, destination: usize) {
    match &mut ops[at] {
        Op::CompareBranch(_, target)
        | Op::ZeroBranch(_, target)
        | Op::NullBranch(_, target)
        | Op::Goto(target) => *target = destination,
        _ => unreachable!("search branch patch"),
    }
}
