// SPDX-License-Identifier: GPL-3.0-only
//! CLDC 1.1 Hashtable with guest-owned storage and resumable key comparisons.

use super::{gc::AllocationNeed, *};

pub(super) const CLASS: ClassId = ClassId::Hashtable;
const NAME: &[u8] = b"java/util/Hashtable";
const KEY: usize = 1;
const VALUE: usize = 2;
const HASH: usize = 3;
const ENTRY: usize = 4;
const GENERATION: usize = 5;
const EQUAL: usize = 6;
const REHASHED: usize = 7;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Lookup {
    Get,
    ContainsKey,
    Put,
    Remove,
}

impl Lookup {
    const ALL: [Self; 4] = [Self::Get, Self::ContainsKey, Self::Put, Self::Remove];

    fn signature(self) -> (&'static [u8], &'static [u8]) {
        const OBJECT_RESULT: &[u8] = b"(Ljava/lang/Object;)Ljava/lang/Object;";
        match self {
            Self::Get => (b"get", OBJECT_RESULT),
            Self::ContainsKey => (b"containsKey", b"(Ljava/lang/Object;)Z"),
            Self::Put => (
                b"put",
                b"(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;",
            ),
            Self::Remove => (b"remove", OBJECT_RESULT),
        }
    }

    fn result(self) -> ValueType {
        if self == Self::ContainsKey {
            ValueType::Int
        } else {
            ValueType::Reference(ClassId::Object)
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Action {
    Init,
    Clear,
    Size,
    IsEmpty,
    CheckValue,
    CheckTarget,
    Generation,
    Find,
    NextValue,
    Candidate,
    CandidateValue,
    Found(Lookup),
    Missing(Lookup),
    NeedsGrowth,
    Rehash,
    Keys,
    Elements,
}

impl Action {
    pub(super) fn result(self) -> Option<ValueType> {
        match self {
            Self::Size
            | Self::IsEmpty
            | Self::Generation
            | Self::Find
            | Self::NextValue
            | Self::NeedsGrowth => Some(ValueType::Int),
            Self::Candidate | Self::CandidateValue => Some(ValueType::Reference(ClassId::Object)),
            Self::Keys | Self::Elements => Some(ValueType::Reference(ClassId::Enumeration)),
            Self::Found(lookup) | Self::Missing(lookup) => Some(lookup.result()),
            _ => None,
        }
    }

    pub(super) fn can_throw(self, class: ClassId) -> bool {
        matches!(
            (self, class),
            (Self::Init, ClassId::IllegalArgumentException)
                | (
                    Self::CheckValue | Self::CheckTarget,
                    ClassId::NullPointerException
                )
        )
    }
}

pub(super) fn references_enumeration(classes: &[ClassFile<'_>]) -> bool {
    form::references(classes, &[NAME])
        && classes.iter().any(|class| {
            class.constant_pool.iter().any(|entry| {
                let Constant::NameAndType {
                    name_index,
                    descriptor_index,
                } = entry
                else {
                    return false;
                };
                matches!(
                    class.utf8_bytes(*name_index),
                    Some(b"keys") | Some(b"elements")
                ) && class.utf8_bytes(*descriptor_index) == Some(b"()Ljava/util/Enumeration;")
            })
        })
}

pub(super) fn register(environment: &mut ClassEnvironment, classes: &[ClassFile<'_>]) {
    if !form::references(classes, &[NAME]) {
        return;
    }
    let with_enum = references_enumeration(classes);
    environment.by_name.insert(NAME.to_vec(), CLASS);
    let mut methods: Vec<(&[u8], &[u8], u16)> = vec![
        (b"<init>", b"()V", 1),
        (b"<init>", b"(I)V", 1),
        (b"size", b"()I", 1),
        (b"isEmpty", b"()Z", 1),
        (b"clear", b"()V", 1),
        (b"rehash", b"()V", 4),
        (b"contains", b"(Ljava/lang/Object;)Z", 1),
    ];
    if with_enum {
        methods.push((b"keys", b"()Ljava/util/Enumeration;", 1));
        methods.push((b"elements", b"()Ljava/util/Enumeration;", 1));
    }
    for lookup in Lookup::ALL {
        let (name, descriptor) = lookup.signature();
        methods.push((name, descriptor, 1));
    }
    environment.bootstrap.push(ClassInfo {
        id: CLASS,
        name: NAME.to_vec(),
        access_flags: 1,
        superclass: Some(ClassId::Object),
        interfaces: Vec::new(),
        is_interface: false,
        is_abstract: false,
        instance_field_count: 0,
        instance_layout: Vec::new(),
        declared_fields: Vec::new(),
        methods: methods
            .into_iter()
            .map(|(name, descriptor, access_flags)| MethodDeclaration {
                name: name.to_vec(),
                descriptor: descriptor.to_vec(),
                access_flags,
                program_method: None,
            })
            .collect(),
    });
}

pub(super) fn install_fields(
    environment: &mut ClassEnvironment,
    fields: &mut Vec<FieldProgram>,
) -> Result<(), PrepareError> {
    if environment.class(CLASS).is_none() {
        return Ok(());
    }
    let layout = [
        (
            b"vm$entries".as_slice(),
            b"[Ljava/lang/Object;".as_slice(),
            ValueType::Reference(ClassId::ObjectArray),
        ),
        (
            b"vm$buckets",
            b"[I",
            ValueType::Reference(ClassId::IntArray),
        ),
        (b"vm$size", b"I", ValueType::Int),
        (b"vm$generation", b"I", ValueType::Int),
    ];
    if fields.len() + layout.len() > environment.bundle_limits().fields {
        return Err(error(
            0,
            PrepareErrorKind::UnsupportedMethod("field count limit"),
        ));
    }
    fields
        .try_reserve(layout.len())
        .map_err(|_| error(0, PrepareErrorKind::AllocationFailed))?;
    let start = fields.len();
    for (slot, (name, descriptor, value_type)) in layout.into_iter().enumerate() {
        fields.push(FieldProgram {
            owner: CLASS,
            name: name.to_vec(),
            descriptor: descriptor.to_vec(),
            value_type,
            constant_value: None,
            access_flags: 2,
            is_static: false,
            slot,
        });
    }
    // The table is private to the VM. Its arrays cannot be mutated through guest field access.
    let class = environment.class_mut(CLASS).unwrap();
    class.instance_layout = (start..fields.len()).collect();
    class.instance_field_count = layout.len();
    Ok(())
}

pub(super) fn generated(method: &MethodProgram) -> bool {
    method.owner == CLASS && !method.constructor
}

pub(super) fn wrapper_holds_monitor(method: &MethodProgram, position: usize) -> bool {
    generated(method) && vector::generated_wrapper_holds_monitor(method, position)
}

pub(super) fn enqueue(
    index: usize,
    queue: &mut BundleMethodQueue<'_, '_>,
    pc: usize,
) -> Result<usize, PrepareError> {
    let declaration = queue.environment.class(CLASS).unwrap().methods[index].clone();
    if let Some(id) = declaration.program_method {
        return Ok(id);
    }
    let (parameters, return_type) =
        parse_reference_descriptor_in(&declaration.descriptor, queue.environment)
            .ok_or_else(|| error(pc, PrepareErrorKind::InvalidMethodReference))?;
    let method = if declaration.name == b"<init>" {
        let mut method = bootstrap_super_constructor(CLASS, 1);
        method.parameters = parameters;
        method.max_locals = method.parameters.len() + 1;
        method.descriptor = declaration.descriptor;
        method.instructions.insert(
            2,
            Instruction {
                pc: 4,
                op: Op::Hashtable(Action::Init),
            },
        );
        method.instructions[3].pc = 5;
        method.code_len = 6;
        method
    } else {
        let mut ops = vec![Op::LoadReference(0), Op::MonitorEnter];
        let exception = if let Some(lookup) = Lookup::ALL.into_iter().find(|lookup| {
            lookup.signature()
                == (
                    declaration.name.as_slice(),
                    declaration.descriptor.as_slice(),
                )
        }) {
            build_lookup(lookup, &mut ops, queue, pc)?;
            REHASHED + 1
        } else if declaration.name == b"contains" {
            build_contains(&mut ops, queue, pc)?;
            REHASHED + 1
        } else {
            let action = match declaration.name.as_slice() {
                b"size" => Action::Size,
                b"isEmpty" => Action::IsEmpty,
                b"clear" => Action::Clear,
                b"rehash" => Action::Rehash,
                b"keys" => Action::Keys,
                b"elements" => Action::Elements,
                _ => return Err(error(pc, PrepareErrorKind::UnresolvedMethod)),
            };
            ops.push(Op::Hashtable(action));
            1
        };
        vector::synchronized_method(
            CLASS,
            declaration,
            parameters,
            return_type,
            ops,
            exception,
            2,
        )
    };
    queue
        .methods
        .try_reserve(1)
        .map_err(|_| error(pc, PrepareErrorKind::AllocationFailed))?;
    let id = queue.methods.len();
    queue.methods.push(Some(method));
    queue.environment.class_mut(CLASS).unwrap().methods[index].program_method = Some(id);
    Ok(id)
}

fn build_lookup(
    lookup: Lookup,
    ops: &mut Vec<Op>,
    queue: &mut BundleMethodQueue<'_, '_>,
    pc: usize,
) -> Result<(), PrepareError> {
    let hash = byte_io::virtual_site(queue, ClassId::Object, b"hashCode", b"()I", pc)?;
    let equals = byte_io::virtual_site(
        queue,
        ClassId::Object,
        b"equals",
        b"(Ljava/lang/Object;)Z",
        pc,
    )?;
    let rehash = if lookup == Lookup::Put {
        ops.extend([
            Op::Hashtable(Action::CheckValue),
            Op::Push(0),
            Op::StoreInt(REHASHED),
        ]);
        Some(byte_io::virtual_site(queue, CLASS, b"rehash", b"()V", pc)?)
    } else {
        None
    };
    ops.extend([
        Op::LoadReference(KEY),
        Op::CallInstance(hash),
        Op::StoreInt(HASH),
    ]);
    let restart = ops.len();
    ops.extend([
        Op::Hashtable(Action::Generation),
        Op::StoreInt(GENERATION),
        Op::Push(-1),
        Op::StoreInt(ENTRY),
    ]);
    let find = ops.len();
    ops.extend([
        Op::Hashtable(Action::Find),
        Op::StoreInt(ENTRY),
        Op::LoadInt(ENTRY),
    ]);
    let miss = ops.len();
    ops.push(Op::ZeroBranch(Comparison::Less, 0));
    ops.extend([
        Op::Hashtable(Action::Candidate),
        Op::LoadReference(KEY),
        Op::CallInstance(equals),
        Op::StoreInt(EQUAL),
        Op::LoadInt(GENERATION),
        Op::Hashtable(Action::Generation),
        Op::CompareBranch(Comparison::NotEqual, restart),
        Op::LoadInt(EQUAL),
    ]);
    ops.push(Op::ZeroBranch(Comparison::Equal, find));
    ops.push(Op::Hashtable(Action::Found(lookup)));
    let done = ops.len();
    ops.push(Op::Goto(0));
    ops[miss] = Op::ZeroBranch(Comparison::Less, ops.len());
    if let Some(rehash) = rehash {
        let insert = ops.len() + 9;
        ops.extend([
            Op::LoadInt(REHASHED),
            Op::ZeroBranch(Comparison::NotEqual, insert),
            Op::Hashtable(Action::NeedsGrowth),
            Op::ZeroBranch(Comparison::Equal, insert),
            Op::Push(1),
            Op::StoreInt(REHASHED),
            Op::LoadReference(0),
            Op::CallInstance(rehash),
            Op::Goto(restart),
        ]);
    }
    ops.push(Op::Hashtable(Action::Missing(lookup)));
    ops[done] = Op::Goto(ops.len());
    Ok(())
}

fn build_contains(
    ops: &mut Vec<Op>,
    queue: &mut BundleMethodQueue<'_, '_>,
    pc: usize,
) -> Result<(), PrepareError> {
    let equals = byte_io::virtual_site(
        queue,
        ClassId::Object,
        b"equals",
        b"(Ljava/lang/Object;)Z",
        pc,
    )?;
    ops.push(Op::Hashtable(Action::CheckTarget));
    let restart = ops.len();
    ops.extend([
        Op::Hashtable(Action::Generation),
        Op::StoreInt(GENERATION),
        Op::Push(-1),
        Op::StoreInt(ENTRY),
    ]);
    let find = ops.len();
    ops.extend([
        Op::Hashtable(Action::NextValue),
        Op::StoreInt(ENTRY),
        Op::LoadInt(ENTRY),
    ]);
    let miss = ops.len();
    ops.push(Op::ZeroBranch(Comparison::Less, 0));
    ops.extend([
        Op::Hashtable(Action::CandidateValue),
        Op::LoadReference(KEY),
        Op::CallInstance(equals),
        Op::StoreInt(EQUAL),
        Op::LoadInt(GENERATION),
        Op::Hashtable(Action::Generation),
        Op::CompareBranch(Comparison::NotEqual, restart),
        Op::LoadInt(EQUAL),
    ]);
    ops.push(Op::ZeroBranch(Comparison::Equal, find));
    ops.push(Op::Push(1));
    let done = ops.len();
    ops.push(Op::Goto(0));
    ops[miss] = Op::ZeroBranch(Comparison::Less, ops.len());
    ops.push(Op::Push(0));
    ops[done] = Op::Goto(ops.len());
    Ok(())
}

#[derive(Clone, Copy)]
struct Table {
    entries: ObjectId,
    buckets: ObjectId,
    size: usize,
    generation: i32,
    capacity: usize,
}

impl Table {
    fn get(objects: &[ObjectRecord], receiver: ObjectId) -> Option<Self> {
        let fields = heap_object(objects, receiver)?.instance_fields()?;
        let &[Value::Object(entries), Value::Object(buckets), Value::Int(size), Value::Int(generation), ..] =
            fields
        else {
            return None;
        };
        let entry_array = heap_object(objects, entries)?;
        let hash_array = heap_object(objects, buckets)?;
        if entry_array.class != ClassId::ObjectArray || hash_array.class != ClassId::IntArray {
            return None;
        }
        let (ObjectBody::ReferenceArray(entries_data), ObjectBody::IntArray(hashes_data)) =
            (&entry_array.body, &hash_array.body)
        else {
            return None;
        };
        let capacity = hashes_data.len() / 3;
        let size = usize::try_from(size).ok()?;
        if capacity == 0
            || entries_data.len() != 2 * capacity
            || hashes_data.len() != 3 * capacity
            || size >= capacity
        {
            return None;
        }
        Some(Self {
            entries,
            buckets,
            size,
            generation,
            capacity,
        })
    }

    fn arrays(self, objects: &[ObjectRecord]) -> (&[ObjectId], &[i32]) {
        let ObjectBody::ReferenceArray(entries) = &heap_object(objects, self.entries).unwrap().body
        else {
            unreachable!("validated Hashtable entries")
        };
        let ObjectBody::IntArray(hashes) = &heap_object(objects, self.buckets).unwrap().body else {
            unreachable!("validated Hashtable hashes")
        };
        (entries, hashes)
    }

    fn needs_growth(self) -> bool {
        self.size + 1 > self.capacity * 3 / 4
    }

    fn bucket(self, hash: i32) -> usize {
        hash as u32 as usize % self.capacity
    }

    // Bucket heads, cached hashes and successor links occupy consecutive ranges.
    fn hash_index(self, entry: usize) -> usize {
        self.capacity + entry
    }

    fn next_index(self, entry: usize) -> usize {
        2 * self.capacity + entry
    }

    fn find(
        self,
        objects: &[ObjectRecord],
        hash: i32,
        previous: i32,
    ) -> Result<i32, ExecutionError> {
        let (_, buckets) = self.arrays(objects);
        let mut link = if previous == -1 {
            buckets[self.bucket(hash)]
        } else {
            let link = previous
                .checked_add(1)
                .ok_or(ExecutionError::InvalidHeapState)?;
            let entry = Self::entry(link, self.size)?.ok_or(ExecutionError::InvalidHeapState)?;
            buckets[self.next_index(entry)]
        };
        for _ in 0..self.size {
            let Some(entry) = Self::entry(link, self.size)? else {
                return Ok(-1);
            };
            if buckets[self.hash_index(entry)] == hash {
                return Ok(entry as i32);
            }
            link = buckets[self.next_index(entry)];
        }
        if link == 0 {
            Ok(-1)
        } else {
            Err(ExecutionError::InvalidHeapState)
        }
    }

    fn entry(link: i32, size: usize) -> Result<Option<usize>, ExecutionError> {
        if link == 0 {
            return Ok(None);
        }
        usize::try_from(link)
            .ok()
            .and_then(|link| link.checked_sub(1))
            .filter(|&entry| entry < size)
            .map(Some)
            .ok_or(ExecutionError::InvalidHeapState)
    }
}

fn initial_capacity(frame: &IntFrame) -> Result<usize, StringFault> {
    match frame.locals.get(1).copied().flatten() {
        None => Ok(11),
        Some(Value::Int(value)) => usize::try_from(value.max(1))
            .ok()
            .filter(|_| value >= 0)
            .ok_or(StringFault::Guest(ClassId::IllegalArgumentException)),
        _ => Err(ExecutionError::InvalidHeapState.into()),
    }
}

fn receiver(frame: &IntFrame) -> Option<ObjectId> {
    match frame.locals.first()? {
        Some(Value::Object(id)) => Some(*id),
        _ => None,
    }
}

pub(super) fn allocation_need(
    action: Action,
    frame: &IntFrame,
    objects: &[ObjectRecord],
) -> Option<AllocationNeed> {
    let capacity = match action {
        Action::Init => match initial_capacity(frame) {
            Ok(capacity) => capacity,
            Err(_) => return Some(AllocationNeed::Object),
        },
        Action::Rehash => Table::get(objects, receiver(frame)?)?.capacity * 2 + 1,
        Action::Missing(Lookup::Put) => {
            let table = Table::get(objects, receiver(frame)?)?;
            if !table.needs_growth() {
                return None;
            }
            table.capacity * 2 + 1
        }
        Action::CheckValue => return Some(AllocationNeed::Object),
        Action::Keys | Action::Elements => {
            let size = Table::get(objects, receiver(frame)?)?.size;
            return Some(AllocationNeed::ArrayBatch {
                objects: 3,
                bytes: size.saturating_mul(ArrayKind::Reference.element_bytes()),
            });
        }
        _ => return None,
    };
    Some(AllocationNeed::ArrayBatch {
        objects: 2,
        bytes: capacity.saturating_mul(
            2 * ArrayKind::Reference.element_bytes() + 3 * ArrayKind::Int.element_bytes(),
        ),
    })
}

impl IntMachine {
    fn hashtable_fields(&mut self, receiver: ObjectId) -> &mut [Value] {
        heap_object_mut(&mut self.objects, receiver)
            .and_then(ObjectRecord::instance_fields_mut)
            .expect("Hashtable receiver")
    }

    fn allocate_table(
        &mut self,
        capacity: usize,
        size: usize,
        generation: i32,
    ) -> Result<Table, ExecutionError> {
        let entries = capacity
            .checked_mul(2)
            .ok_or(ExecutionError::ArrayLimitExceeded)?;
        let bucket_words = capacity
            .checked_mul(3)
            .ok_or(ExecutionError::ArrayLimitExceeded)?;
        if self.objects.len().saturating_add(2) > self.heap_limits.object_records {
            return Err(ExecutionError::ObjectLimitExceeded);
        }
        if gc::under_pressure(
            self,
            AllocationNeed::ArrayBatch {
                objects: 2,
                bytes: capacity.saturating_mul(
                    2 * ArrayKind::Reference.element_bytes() + 3 * ArrayKind::Int.element_bytes(),
                ),
            },
        ) {
            return Err(ExecutionError::ArrayLimitExceeded);
        }
        self.array_allocation_budget(ArrayKind::Int, bucket_words)?;

        Ok(Table {
            entries: self.allocate_array(ClassId::ObjectArray, entries)?,
            buckets: self.allocate_array(ClassId::IntArray, bucket_words)?,
            capacity,
            size,
            generation,
        })
    }

    fn install_table(&mut self, receiver: ObjectId, table: Table) {
        self.hashtable_fields(receiver)[..4].copy_from_slice(&[
            Value::Object(table.entries),
            Value::Object(table.buckets),
            Value::Int(table.size as i32),
            Value::Int(table.generation),
        ]);
    }

    fn hashtable_entries(&mut self, table: Table) -> &mut [ObjectId] {
        let ObjectBody::ReferenceArray(entries) =
            &mut heap_object_mut(&mut self.objects, table.entries)
                .unwrap()
                .body
        else {
            unreachable!("validated Hashtable entries")
        };
        entries
    }

    fn hashtable_buckets(&mut self, table: Table) -> &mut [i32] {
        let ObjectBody::IntArray(buckets) = &mut heap_object_mut(&mut self.objects, table.buckets)
            .unwrap()
            .body
        else {
            unreachable!("validated Hashtable buckets")
        };
        buckets
    }

    fn add_entry(&mut self, table: Table, slot: usize, key: ObjectId, value: ObjectId, hash: i32) {
        self.hashtable_entries(table)[slot * 2..slot * 2 + 2].copy_from_slice(&[key, value]);
        let buckets = self.hashtable_buckets(table);
        let bucket = table.bucket(hash);
        buckets[table.hash_index(slot)] = hash;
        buckets[table.next_index(slot)] = buckets[bucket];
        buckets[bucket] = slot as i32 + 1;
    }

    fn grow_table(&mut self, table: Table) -> Result<Table, ExecutionError> {
        let resized = self.allocate_table(
            table.capacity * 2 + 1,
            table.size,
            table.generation.wrapping_add(1),
        )?;
        for slot in 0..table.size {
            let (entries, buckets) = table.arrays(&self.objects);
            self.add_entry(
                resized,
                slot,
                entries[slot * 2],
                entries[slot * 2 + 1],
                buckets[table.hash_index(slot)],
            );
        }
        Ok(resized)
    }

    fn entry_link(table: Table, buckets: &[i32], slot: usize) -> Result<usize, ExecutionError> {
        let mut index = table.bucket(buckets[table.hash_index(slot)]);
        for _ in 0..table.size {
            let entry = Table::entry(buckets[index], table.size)?
                .ok_or(ExecutionError::InvalidHeapState)?;
            if entry == slot {
                return Ok(index);
            }
            index = table.next_index(entry);
        }
        Err(ExecutionError::InvalidHeapState)
    }

    fn remove_entry(&mut self, table: Table, slot: usize) -> Result<(), ExecutionError> {
        let last = table.size - 1;
        let buckets = self.hashtable_buckets(table);
        let link = Self::entry_link(table, buckets, slot)?;
        buckets[link] = buckets[table.next_index(slot)];

        // Swapping in the last entry keeps iteration and rehash proportional to size.
        if last != slot {
            let link = Self::entry_link(table, buckets, last)?;
            buckets[link] = slot as i32 + 1;
            buckets[table.hash_index(slot)] = buckets[table.hash_index(last)];
            buckets[table.next_index(slot)] = buckets[table.next_index(last)];
        }
        buckets[table.hash_index(last)] = 0;
        buckets[table.next_index(last)] = 0;

        let entries = self.hashtable_entries(table);
        let key = entries[last * 2];
        let value = entries[last * 2 + 1];
        entries[slot * 2..slot * 2 + 2].copy_from_slice(&[key, value]);
        entries[last * 2..last * 2 + 2].fill(ObjectId(0));
        Ok(())
    }

    pub(super) fn call_hashtable(
        &mut self,
        current: usize,
        action: Action,
    ) -> Result<Option<Value>, StringFault> {
        let frame = &self.frames[current];
        let receiver = receiver(frame).ok_or(ExecutionError::InvalidHeapState)?;
        let local = |slot| {
            frame
                .locals
                .get(slot)
                .copied()
                .flatten()
                .ok_or(ExecutionError::InvalidHeapState)
        };
        let number = |slot| match local(slot)? {
            Value::Int(value) => Ok(value),
            _ => Err(ExecutionError::InvalidHeapState),
        };
        let object = |slot| match local(slot)? {
            Value::Object(value) => Ok(value),
            _ => Err(ExecutionError::InvalidHeapState),
        };
        if action == Action::Init {
            let capacity = initial_capacity(frame)?;
            let table = self.allocate_table(capacity, 0, 0)?;
            self.install_table(receiver, table);
            return Ok(None);
        }
        let mut table =
            Table::get(&self.objects, receiver).ok_or(ExecutionError::InvalidHeapState)?;
        match action {
            Action::Init => unreachable!("constructor handled"),
            Action::Size => Ok(Some(Value::Int(table.size as i32))),
            Action::IsEmpty => Ok(Some(Value::Int(i32::from(table.size == 0)))),
            Action::Generation => Ok(Some(Value::Int(table.generation))),
            Action::CheckValue => {
                if local(VALUE)? == Value::Null {
                    return Err(StringFault::Guest(ClassId::NullPointerException));
                }
                Ok(None)
            }
            Action::CheckTarget => {
                if local(KEY)? == Value::Null {
                    return Err(StringFault::Guest(ClassId::NullPointerException));
                }
                Ok(None)
            }
            Action::Find => {
                let found = table.find(&self.objects, number(HASH)?, number(ENTRY)?)?;
                Ok(Some(Value::Int(found)))
            }
            Action::NextValue => {
                let next = number(ENTRY)?
                    .checked_add(1)
                    .ok_or(ExecutionError::InvalidHeapState)?;
                let found = if usize::try_from(next).is_ok_and(|slot| slot < table.size) {
                    next
                } else {
                    -1
                };
                Ok(Some(Value::Int(found)))
            }
            Action::CandidateValue => {
                let slot = usize::try_from(number(ENTRY)?)
                    .ok()
                    .filter(|&slot| slot < table.size)
                    .ok_or(ExecutionError::InvalidHeapState)?;
                let (entries, _) = table.arrays(&self.objects);
                let value = entries[2 * slot + 1];
                if value == ObjectId(0) {
                    return Err(ExecutionError::InvalidHeapState.into());
                }
                Ok(Some(Value::Object(value)))
            }
            Action::Candidate | Action::Found(_) => {
                let hash = number(HASH)?;
                let slot = usize::try_from(number(ENTRY)?)
                    .ok()
                    .filter(|&slot| slot < table.size)
                    .ok_or(ExecutionError::InvalidHeapState)?;
                let (entries, buckets) = table.arrays(&self.objects);
                let key = entries[2 * slot];
                let value = entries[2 * slot + 1];
                if key == ObjectId(0)
                    || value == ObjectId(0)
                    || buckets[table.hash_index(slot)] != hash
                {
                    return Err(ExecutionError::InvalidHeapState.into());
                }
                let result = match action {
                    Action::Candidate => Value::Object(key),
                    Action::Found(Lookup::ContainsKey) => Value::Int(1),
                    Action::Found(Lookup::Get) => Value::Object(value),
                    Action::Found(Lookup::Put) => {
                        self.hashtable_entries(table)[slot * 2 + 1] = object(VALUE)?;
                        Value::Object(value)
                    }
                    Action::Found(Lookup::Remove) => {
                        self.remove_entry(table, slot)?;
                        table.size -= 1;
                        table.generation = table.generation.wrapping_add(1);
                        self.install_table(receiver, table);
                        Value::Object(value)
                    }
                    _ => unreachable!("lookup result"),
                };
                Ok(Some(result))
            }
            Action::Missing(lookup) => {
                if lookup == Lookup::Put {
                    let (key, value, hash) = (object(KEY)?, object(VALUE)?, number(HASH)?);
                    if table.needs_growth() {
                        table = self.grow_table(table)?;
                    }
                    self.add_entry(table, table.size, key, value, hash);
                    table.size += 1;
                    table.generation = table.generation.wrapping_add(1);
                    self.install_table(receiver, table);
                }
                Ok(Some(if lookup == Lookup::ContainsKey {
                    Value::Int(0)
                } else {
                    Value::Null
                }))
            }
            Action::Clear => {
                self.hashtable_entries(table)[..table.size * 2].fill(ObjectId(0));
                self.hashtable_buckets(table).fill(0);
                table.size = 0;
                table.generation = table.generation.wrapping_add(1);
                self.install_table(receiver, table);
                Ok(None)
            }
            Action::NeedsGrowth => Ok(Some(Value::Int(i32::from(table.needs_growth())))),
            Action::Rehash => {
                let table = self.grow_table(table)?;
                self.install_table(receiver, table);
                Ok(None)
            }
            Action::Keys | Action::Elements => {
                let offset = usize::from(action == Action::Elements);
                let items: Vec<ObjectId> = {
                    let (entries, _) = table.arrays(&self.objects);
                    (0..table.size)
                        .map(|slot| entries[slot * 2 + offset])
                        .collect()
                };
                if self.objects.len().saturating_add(3) > self.heap_limits.object_records {
                    return Err(ExecutionError::ObjectLimitExceeded.into());
                }
                let array_id = self.allocate_array(ClassId::ObjectArray, items.len())?;
                if let ObjectBody::ReferenceArray(dst) =
                    &mut heap_object_mut(&mut self.objects, array_id).unwrap().body
                {
                    dst.copy_from_slice(&items);
                }
                let vector_id = self.allocate_object(ClassId::Vector)?;
                let vector_obj = heap_object_mut(&mut self.objects, vector_id).unwrap();
                vector_obj.construction_complete = true;
                if let Some(fields) = vector_obj.instance_fields_mut() {
                    fields[0] = Value::Object(array_id);
                    fields[1] = Value::Int(items.len() as i32);
                    fields[2] = Value::Int(0);
                }
                let enum_id = self.allocate_object(ClassId::VectorEnumeration)?;
                let enum_obj = heap_object_mut(&mut self.objects, enum_id).unwrap();
                enum_obj.construction_complete = true;
                if let Some(fields) = enum_obj.instance_fields_mut() {
                    fields[0] = Value::Object(vector_id);
                    fields[1] = Value::Int(0);
                }
                Ok(Some(Value::Object(enum_id)))
            }
        }
    }
}

pub(super) fn valid_object(
    program: &IntProgram,
    object: &ObjectRecord,
    objects: &[ObjectRecord],
) -> bool {
    if !object.construction_complete
        || !program.class_environment.is_assignable(object.class, CLASS)
    {
        return true;
    }
    let Some(table) = Table::get(objects, object.id) else {
        return false;
    };
    let (entries, buckets) = table.arrays(objects);
    if table.size > table.capacity * 3 / 4
        || entries[..table.size * 2].contains(&ObjectId(0))
        || entries[table.size * 2..]
            .iter()
            .any(|&entry| entry != ObjectId(0))
        || buckets[table.hash_index(table.size)..table.next_index(0)]
            .iter()
            .any(|&hash| hash != 0)
        || buckets[table.next_index(table.size)..]
            .iter()
            .any(|&link| link != 0)
    {
        return false;
    }
    let mut count = 0;
    // Repeated links in a single chain imply a cycle. A link from a
    // different chain fails the hash-to-bucket check.
    for bucket in 0..table.capacity {
        let mut link = buckets[bucket];
        while link != 0 {
            let Ok(Some(entry)) = Table::entry(link, table.size) else {
                return false;
            };
            if count == table.size || table.bucket(buckets[table.hash_index(entry)]) != bucket {
                return false;
            }
            count += 1;
            link = buckets[table.next_index(entry)];
        }
    }
    count == table.size
}
