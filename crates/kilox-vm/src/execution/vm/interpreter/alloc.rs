// SPDX-License-Identifier: GPL-3.0-only

use super::super::*;

impl IntMachine {
    /// Create a logical fork without copying bound callback authority.
    ///
    /// A bound source produces an unbound fork while remaining bound itself.
    /// Unbound and retired binding states are preserved. A pending pure request
    /// can be reissued after the fork receives fresh host identities; a pending
    /// unsupported resource request remains unavailable. Equality includes the
    /// binding state, so a bound machine and its detached fork are unequal.
    ///
    /// This is an explicit operation rather than [`Clone`]: Rust documents that
    /// for a type implementing both `Clone` and `Eq`, `x.clone() == x` is
    /// required. Dropping callback authority would violate that law
    /// ([Rust `Clone` and `PartialEq`/`Eq`](https://doc.rust-lang.org/std/clone/trait.Clone.html#clone-and-partialeqeq)).
    pub fn fork_detached(&self) -> Self {
        Self {
            program: self.program.clone(),
            hot_methods: std::sync::Arc::clone(&self.hot_methods),
            uses_byte_io: self.uses_byte_io,
            incomplete_cleanup_always: self.incomplete_cleanup_always,
            call_site_flags: self.call_site_flags.clone(),
            frames: self.frames.clone(),
            frame_scratch: Vec::new(),
            has_synchronized_methods: self.has_synchronized_methods,
            exited_method_monitors: Vec::new(),
            objects: self.objects.clone(),
            string_bytes: self.string_bytes,
            image_bytes: self.image_bytes,
            fixed_array_bytes: self.fixed_array_bytes,
            literal_string_ids: self.literal_string_ids.clone(),
            user_instance_field_slots_total: self.user_instance_field_slots_total,
            heap_limits: self.heap_limits,
            out_of_memory: self.out_of_memory,
            next_object_id: self.next_object_id,
            incomplete_scan_from: self.incomplete_scan_from,
            incomplete_clean: self.incomplete_clean,
            static_fields: self.static_fields.clone(),
            class_initialization: self.class_initialization.clone(),
            user_class_initialized: self.user_class_initialized.clone(),
            has_pending_class_init: self.has_pending_class_init,
            has_erroneous_class_init: self.has_erroneous_class_init,
            outcome: self.outcome,
            pending_host_call: self.pending_host_call,
            next_request_sequence: self.next_request_sequence,
            host_binding: if matches!(self.host_binding, HostBindingState::Bound { .. }) {
                HostBindingState::Unbound
            } else {
                self.host_binding
            },
            host_object_scope: next_host_object_scope(),
            gc_collections: 0,
            gc_reclaimed_objects: 0,
            trace: None,
            profile: self.profile.fork_detached(),
        }
    }

    pub(in crate::execution) fn available_object_id(&self) -> Result<ObjectId, ExecutionError> {
        self.next_object_id
            .checked_add(1)
            .ok_or(ExecutionError::ObjectIdExhausted)?;
        Ok(ObjectId(self.next_object_id))
    }

    pub(in crate::execution) fn consume_object_id(&mut self, id: ObjectId) {
        debug_assert_eq!(self.next_object_id, id.0);
        self.next_object_id = id.0.checked_add(1).expect("reserved object identity");
    }

    pub(in crate::execution) fn host_handle(&self, id: ObjectId) -> HostObjectHandle {
        HostObjectHandle::new(id, self.host_object_scope)
    }

    pub(in crate::execution) fn resolve_host_handle(
        &self,
        handle: HostObjectHandle,
    ) -> Option<ObjectId> {
        (handle.scope == self.host_object_scope).then_some(handle.object_id)
    }

    pub(in crate::execution) fn create(program: IntProgram, arguments: &[Value]) -> Self {
        let frame = IntFrame::new(
            program.entry,
            &program.methods[program.entry],
            None,
            arguments,
            None,
        );
        let mut machine = Self::without_frames(program);
        machine.frames.push(frame);
        if let Err(reason) = standard_streams::install_standard(&mut machine)
            .and_then(|()| machine.reserve_out_of_memory())
        {
            machine.outcome = MachineOutcome::Failed(reason);
        }
        machine
    }

    pub(in crate::execution) fn without_frames(program: IntProgram) -> Self {
        Self::without_frames_with_heap_limits(program, MidletHeapLimits::default())
    }

    #[cfg(test)]
    pub(in crate::execution) fn without_frames_with_object_record_limit(
        program: IntProgram,
        object_record_limit: usize,
    ) -> Self {
        Self::without_frames_with_heap_limits(program, test_heap_limits(object_record_limit))
    }

    pub(in crate::execution) fn without_frames_with_heap_limits(
        program: IntProgram,
        heap_limits: MidletHeapLimits,
    ) -> Self {
        let has_synchronized_methods = program.methods.iter().any(uses_implicit_monitor);
        let class_initialization = class_init::initial_states(&program);
        let mut user_class_initialized = vec![true; program.class_environment.users.len()];
        for (&class, &status) in &class_initialization {
            if let ClassId::User(index) = class {
                user_class_initialized[usize::from(index)] =
                    status == class_init::Status::Initialized;
            }
        }
        let static_fields = program
            .fields
            .iter()
            .filter(|field| field.is_static)
            .map(|field| {
                if class_initialization.contains_key(&field.owner) {
                    default_value(field.value_type)
                } else {
                    field.initial_value()
                }
            })
            .collect();
        let has_pending_class_init = !class_initialization.is_empty();
        let literal_count = program.string_literals.len();
        let uses_media = media::uses(&program);
        let uses_http = http_connection::uses(&program);
        let uses_byte_io = byte_io::uses(&program);
        let incomplete_cleanup_always =
            uses_strings(&program) || uses_http || uses_byte_io || byte_input::uses(&program);
        let call_site_flags = program
            .call_sites
            .iter()
            .map(|site| {
                let mut flags = 0u8;
                if uses_http
                    && site.targets.iter().any(|&(_, target)| {
                        program
                            .methods
                            .get(target)
                            .and_then(http_connection::native_call)
                            .is_some()
                    })
                {
                    flags |= CALL_SITE_MAY_HTTP;
                }
                if uses_byte_io
                    && site.targets.iter().any(|&(_, target)| {
                        program
                            .methods
                            .get(target)
                            .and_then(byte_io::native_call)
                            .is_some()
                    })
                {
                    flags |= CALL_SITE_MAY_BYTE_IO;
                }
                flags
            })
            .collect();
        let hot_methods = hot_ops::compile_program(&program);
        let profile: Box<dyn VmProfile> = if program
            .class_environment
            .users
            .iter()
            .any(|info| {
                !is_placeholder_name(&info.name)
                    && matches!(info.id, ClassId::User(index) if usize::from(index) >= program.class_environment.guest_offset && program.class_environment.guest_offset > 0)
            }) {
            Box::new(MidpProfileState {
                uses_media,
                ..MidpProfileState::default()
            })
        } else {
            Box::new(NoProfile::default())
        };
        Self {
            program,
            hot_methods,
            uses_byte_io,
            incomplete_cleanup_always,
            call_site_flags,
            frames: Vec::new(),
            frame_scratch: Vec::new(),
            has_synchronized_methods,
            exited_method_monitors: Vec::new(),
            objects: super::heap::ObjectHeap::new(),
            string_bytes: 0,
            image_bytes: 0,
            fixed_array_bytes: 0,
            literal_string_ids: vec![None; literal_count],
            user_instance_field_slots_total: Some((0, 0)),
            heap_limits,
            out_of_memory: None,
            next_object_id: 1,
            incomplete_scan_from: 1,
            incomplete_clean: true,
            static_fields,
            class_initialization,
            user_class_initialized,
            has_pending_class_init,
            has_erroneous_class_init: false,
            outcome: MachineOutcome::Running,
            pending_host_call: None,
            next_request_sequence: 1,
            host_binding: HostBindingState::Unbound,
            host_object_scope: next_host_object_scope(),
            gc_collections: 0,
            gc_reclaimed_objects: 0,
            trace: None,
            profile,
        }
    }

    pub(in crate::execution) fn copy_array(
        &mut self,
        source: Value,
        source_offset: i32,
        destination: Value,
        destination_offset: i32,
        length: i32,
    ) -> Result<(), ClassId> {
        if source == Value::Null || destination == Value::Null {
            return Err(ClassId::NullPointerException);
        }
        let (Value::Object(source), Value::Object(destination)) = (source, destination) else {
            unreachable!("verified arraycopy references")
        };
        let source_index = object_index(&self.objects, source).expect("live array");
        let destination_index = object_index(&self.objects, destination).expect("live array");
        let source_object = &self.objects[source_index];
        let destination_object = &self.objects[destination_index];
        let environment = &self.program.class_environment;
        let reference_components = environment
            .reference_component(source_object.class)
            .zip(environment.reference_component(destination_object.class));
        if !is_array_class(source_object.class)
            || (source_object.class != destination_object.class && reference_components.is_none())
        {
            return Err(ClassId::ArrayStoreException);
        }
        let source_len = source_object.array_len().expect("validated array body");
        let destination_len = destination_object
            .array_len()
            .expect("validated array body");
        if source_offset < 0 || destination_offset < 0 || length < 0 {
            return Err(ClassId::IndexOutOfBoundsException);
        }
        let source_offset = source_offset as usize;
        let destination_offset = destination_offset as usize;
        let length = length as usize;
        let source_end = source_offset
            .checked_add(length)
            .filter(|end| *end <= source_len)
            .ok_or(ClassId::IndexOutOfBoundsException)?;
        let destination_end = destination_offset
            .checked_add(length)
            .filter(|end| *end <= destination_len)
            .ok_or(ClassId::IndexOutOfBoundsException)?;
        if source == destination {
            match &mut self.objects[source_index].body {
                ObjectBody::IntArray(values) => {
                    values.copy_within(source_offset..source_end, destination_offset)
                }
                ObjectBody::ByteArray(values) => {
                    values.copy_within(source_offset..source_end, destination_offset)
                }
                ObjectBody::BooleanArray(values) => {
                    values.copy_within(source_offset..source_end, destination_offset)
                }
                ObjectBody::CharArray(values) => {
                    values.copy_within(source_offset..source_end, destination_offset)
                }
                ObjectBody::ShortArray(values) => {
                    values.copy_within(source_offset..source_end, destination_offset)
                }
                ObjectBody::LongArray(values) => {
                    values.copy_within(source_offset..source_end, destination_offset)
                }
                ObjectBody::FloatArray(values) => {
                    values.copy_within(source_offset..source_end, destination_offset)
                }
                ObjectBody::DoubleArray(values) => {
                    values.copy_within(source_offset..source_end, destination_offset)
                }
                ObjectBody::ReferenceArray(values) => {
                    values.copy_within(source_offset..source_end, destination_offset)
                }
                _ => unreachable!("validated arraycopy kind"),
            }
        } else {
            let prefix = if let Some((_, destination_component)) = reference_components
                .filter(|(source, destination)| !environment.is_assignable(*source, *destination))
            {
                let ObjectBody::ReferenceArray(from) = &source_object.body else {
                    unreachable!("validated reference array");
                };
                from[source_offset..source_end]
                    .iter()
                    .position(|id| {
                        id.0 != 0
                            && !runtime_value_assignable(
                                Value::Object(*id),
                                ValueType::Reference(destination_component),
                                environment,
                                &self.objects,
                            )
                    })
                    .unwrap_or(length)
            } else {
                length
            };
            let (source, destination) =
                distinct_objects_mut(&mut self.objects, source_index, destination_index);
            match (&source.body, &mut destination.body) {
                (ObjectBody::IntArray(from), ObjectBody::IntArray(to)) => to
                    [destination_offset..destination_end]
                    .copy_from_slice(&from[source_offset..source_end]),
                (ObjectBody::ByteArray(from), ObjectBody::ByteArray(to)) => to
                    [destination_offset..destination_end]
                    .copy_from_slice(&from[source_offset..source_end]),
                (ObjectBody::BooleanArray(from), ObjectBody::BooleanArray(to)) => to
                    [destination_offset..destination_end]
                    .copy_from_slice(&from[source_offset..source_end]),
                (ObjectBody::CharArray(from), ObjectBody::CharArray(to)) => to
                    [destination_offset..destination_end]
                    .copy_from_slice(&from[source_offset..source_end]),
                (ObjectBody::ShortArray(from), ObjectBody::ShortArray(to)) => to
                    [destination_offset..destination_end]
                    .copy_from_slice(&from[source_offset..source_end]),
                (ObjectBody::LongArray(from), ObjectBody::LongArray(to)) => to
                    [destination_offset..destination_end]
                    .copy_from_slice(&from[source_offset..source_end]),
                (ObjectBody::FloatArray(from), ObjectBody::FloatArray(to)) => to
                    [destination_offset..destination_end]
                    .copy_from_slice(&from[source_offset..source_end]),
                (ObjectBody::DoubleArray(from), ObjectBody::DoubleArray(to)) => to
                    [destination_offset..destination_end]
                    .copy_from_slice(&from[source_offset..source_end]),
                (ObjectBody::ReferenceArray(from), ObjectBody::ReferenceArray(to)) => to
                    [destination_offset..destination_offset + prefix]
                    .copy_from_slice(&from[source_offset..source_offset + prefix]),
                _ => unreachable!("validated matching arraycopy kinds"),
            }
            if prefix != length {
                return Err(ClassId::ArrayStoreException);
            }
        }
        Ok(())
    }

    pub(in crate::execution) fn array_allocation_budget(
        &mut self,
        kind: ArrayKind,
        length: usize,
    ) -> Result<(), ExecutionError> {
        let bytes = length
            .checked_mul(kind.element_bytes())
            .ok_or(ExecutionError::ArrayLimitExceeded)?;
        if length > kind.element_limit(self.heap_limits) || gc::array_under_pressure(self, bytes) {
            return Err(ExecutionError::ArrayLimitExceeded);
        }
        if self.objects.len() >= self.heap_limits.object_records {
            return Err(ExecutionError::ObjectLimitExceeded);
        }
        self.objects
            .try_reserve(1)
            .map_err(|_| ExecutionError::AllocationFailed)?;
        self.available_object_id()?;
        Ok(())
    }

    pub(in crate::execution) fn install_byte_array(
        &mut self,
        values: Vec<i8>,
    ) -> Result<ObjectId, ExecutionError> {
        self.install_array_body(
            ArrayKind::Byte,
            values.len(),
            ObjectBody::ByteArray(values.into_boxed_slice()),
        )
    }

    pub(in crate::execution) fn install_int_array(
        &mut self,
        values: Vec<i32>,
    ) -> Result<ObjectId, ExecutionError> {
        self.install_array_body(
            ArrayKind::Int,
            values.len(),
            ObjectBody::IntArray(values.into_boxed_slice()),
        )
    }

    fn install_array_body(
        &mut self,
        kind: ArrayKind,
        length: usize,
        body: ObjectBody,
    ) -> Result<ObjectId, ExecutionError> {
        self.array_allocation_budget(kind, length)?;
        let id = self.available_object_id()?;
        self.push_non_user_object(ObjectRecord {
            id,
            class: kind.class(),
            construction_complete: true,
            throwable_trace: None,
            body,
        });
        Ok(id)
    }

    pub(in crate::execution) fn allocate_array(
        &mut self,
        class: ClassId,
        length: usize,
    ) -> Result<ObjectId, ExecutionError> {
        let kind = ArrayKind::of_class(class).expect("verified array allocation");
        self.array_allocation_budget(kind, length)?;
        let body = multi_array::zeroed_body(kind, length)?;
        let id = self.available_object_id()?;
        self.push_non_user_object(ObjectRecord {
            id,
            class,
            construction_complete: true,
            throwable_trace: None,
            body,
        });
        Ok(id)
    }

    /// Borrows the complete Java int array owned by this machine.
    pub fn int_array(&self, id: ObjectId) -> Option<&[i32]> {
        match &heap_object(&self.objects, id)?.body {
            ObjectBody::IntArray(values) => Some(values),
            _ => None,
        }
    }

    /// Borrows signed Java bytes; callers may interpret each element's raw eight bits.
    pub fn byte_array(&self, id: ObjectId) -> Option<&[i8]> {
        match &heap_object(&self.objects, id)?.body {
            ObjectBody::ByteArray(values) => Some(values),
            _ => None,
        }
    }

    pub fn char_array(&self, id: ObjectId) -> Option<&[u16]> {
        match &heap_object(&self.objects, id)?.body {
            ObjectBody::CharArray(values) => Some(values),
            _ => None,
        }
    }

    pub(in crate::execution) fn allocate_object(
        &mut self,
        class: ClassId,
    ) -> Result<ObjectId, ExecutionError> {
        if self.objects.len() >= self.heap_limits.object_records {
            return Err(ExecutionError::ObjectLimitExceeded);
        }
        let info = self
            .program
            .class_environment
            .class(class)
            .ok_or(ExecutionError::UnsupportedClassOperation)?;
        let is_user_class = self.program.class_environment.is_bundle_class(class);
        let mut next_user_slots = self
            .user_instance_field_slots_total
            .and_then(|(len, total)| (len == self.objects.len()).then_some(total));
        if let Some(limit) = self.heap_limits.instance_field_slots {
            if is_user_class {
                let used = match next_user_slots {
                    Some(total) => total,
                    None => user_instance_field_slots(
                        &self.objects,
                        self.profile.arena(),
                        &self.program.class_environment,
                    )
                    .ok_or(ExecutionError::InvalidHeapState)?,
                };
                let updated = used
                    .checked_add(info.instance_layout.len())
                    .filter(|&total| total <= limit)
                    .ok_or(ExecutionError::UserInstanceFieldLimitExceeded)?;
                next_user_slots = Some(updated);
            }
        } else if is_user_class {
            next_user_slots =
                next_user_slots.and_then(|used| used.checked_add(info.instance_layout.len()));
        }
        let mut fields = Vec::new();
        fields
            .try_reserve_exact(info.instance_layout.len())
            .map_err(|_| ExecutionError::AllocationFailed)?;
        for field_id in &info.instance_layout {
            let field = self
                .program
                .fields
                .get(*field_id)
                .ok_or(ExecutionError::UnsupportedClassOperation)?;
            fields.push(default_value(field.value_type));
        }
        let id = self.available_object_id()?;
        self.objects
            .try_reserve(1)
            .map_err(|_| ExecutionError::AllocationFailed)?;
        let body = crate::execution::midp_ui::ui::displayable::init_object_body(
            &self.program.class_environment,
            class,
            fields,
            self.profile.arena_mut(),
        );
        if let Some(ui) = self.profile.ui_mut() {
            ui.register_if_form(id, &body);
        }
        self.objects.push(ObjectRecord {
            id,
            class,
            construction_complete: false,
            throwable_trace: None,
            body,
        });
        self.consume_object_id(id);
        self.user_instance_field_slots_total =
            next_user_slots.map(|total| (self.objects.len(), total));
        self.incomplete_clean = false;
        Ok(id)
    }

    pub(in crate::execution) fn tracked_user_instance_field_slots(&self) -> Option<usize> {
        if let Some((len, total)) = self.user_instance_field_slots_total {
            if len == self.objects.len() {
                debug_assert_eq!(
                    Some(total),
                    user_instance_field_slots(
                        &self.objects,
                        self.profile.arena(),
                        &self.program.class_environment
                    )
                );
                return Some(total);
            }
        }
        user_instance_field_slots(
            &self.objects,
            self.profile.arena(),
            &self.program.class_environment,
        )
    }

    pub(in crate::execution) fn record_non_user_heap_push(&mut self) {
        if let Some((len, _)) = &mut self.user_instance_field_slots_total {
            if *len + 1 == self.objects.len() {
                *len += 1;
            } else {
                self.user_instance_field_slots_total = None;
            }
        }
    }

    pub(in crate::execution) fn push_non_user_object(&mut self, record: ObjectRecord) {
        let id = record.id;
        let complete = record.construction_complete;
        debug_assert!(!self.program.class_environment.is_bundle_class(record.class));
        self.string_bytes += record.string_bytes();
        self.image_bytes += match profile_handle(&record.body) {
            Some((tag, slot)) => self.profile.arena().memory_bytes(tag, slot),
            None => record.image_bytes(),
        };
        self.fixed_array_bytes += record.fixed_array_bytes();
        self.objects.push(record);
        self.consume_object_id(id);
        self.record_non_user_heap_push();
        if complete && self.incomplete_scan_from == id.0 {
            self.incomplete_scan_from = self.next_object_id;
        }
    }

    pub(in crate::execution) fn advance_incomplete_scan_after_complete(&mut self, id: ObjectId) {
        if self.incomplete_scan_from != id.0 {
            return;
        }
        let start = self.objects.partition_point(|record| record.id.0 <= id.0);
        if let Some(next) = self.objects[start..]
            .iter()
            .find(|record| !record.construction_complete)
        {
            self.incomplete_scan_from = next.id.0;
        } else {
            self.incomplete_scan_from = self.next_object_id;
            self.incomplete_clean = true;
        }
    }

    pub(in crate::execution) fn refresh_class_init_flags(&mut self) {
        self.user_class_initialized
            .resize(self.program.class_environment.users.len(), true);
        self.user_class_initialized.fill(true);
        let mut pending = false;
        let mut erroneous = false;
        for (&class, &status) in &self.class_initialization {
            match status {
                class_init::Status::Uninitialized | class_init::Status::Initializing(_) => {
                    pending = true;
                }
                class_init::Status::Erroneous => {
                    erroneous = true;
                }
                class_init::Status::Initialized => {}
            }
            if let ClassId::User(index) = class {
                self.user_class_initialized[usize::from(index)] =
                    status == class_init::Status::Initialized;
            }
        }
        self.has_pending_class_init = pending;
        self.has_erroneous_class_init = erroneous;
    }
}
