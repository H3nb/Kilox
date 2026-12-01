// SPDX-License-Identifier: GPL-3.0-only

use super::*;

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
            ui: self.ui.clone(),
            program: self.program.clone(),
            hot_methods: std::sync::Arc::clone(&self.hot_methods),
            uses_media: self.uses_media,
            uses_byte_io: self.uses_byte_io,
            incomplete_cleanup_always: self.incomplete_cleanup_always,
            call_site_flags: self.call_site_flags.clone(),
            frames: self.frames.clone(),
            frame_scratch: Vec::new(),
            has_synchronized_instance_methods: self.has_synchronized_instance_methods,
            exited_sync_receivers: Vec::new(),
            objects: self.objects.clone(),
            string_bytes: self.string_bytes,
            string_buffer_bytes: self.string_buffer_bytes,
            image_bytes: self.image_bytes,
            fixed_array_bytes: self.fixed_array_bytes,
            record_enumeration_count: self.record_enumeration_count,
            player_objects: self.player_objects.clone(),
            literal_string_ids: self.literal_string_ids.clone(),
            user_instance_field_slots_total: self.user_instance_field_slots_total,
            heap_limits: self.heap_limits,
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
            m3g_runtime: None,
            immediate_3d_renderer: None,
        }
    }

    pub(super) fn available_object_id(&self) -> Result<ObjectId, ExecutionError> {
        self.next_object_id
            .checked_add(1)
            .ok_or(ExecutionError::ObjectIdExhausted)?;
        Ok(ObjectId(self.next_object_id))
    }

    pub(super) fn consume_object_id(&mut self, id: ObjectId) {
        debug_assert_eq!(self.next_object_id, id.0);
        self.next_object_id = id.0.checked_add(1).expect("reserved object identity");
    }

    pub(super) fn needs_explicit_heap_ids(&self) -> bool {
        self.next_object_id != self.objects.len() as u64 + 1
            || self
                .objects
                .iter()
                .enumerate()
                .any(|(index, object)| object.id.0 != index as u64 + 1)
    }

    pub(super) fn host_handle(&self, id: ObjectId) -> HostObjectHandle {
        HostObjectHandle::new(id, self.host_object_scope)
    }

    pub(super) fn resolve_host_handle(&self, handle: HostObjectHandle) -> Option<ObjectId> {
        (handle.scope == self.host_object_scope).then_some(handle.object_id)
    }

    pub fn new(program: IntProgram) -> Self {
        assert_eq!(
            program.entries.len(),
            1,
            "use SchedulerMachine for a multi-root program"
        );
        assert!(
            program.methods[program.entry].parameters.is_empty(),
            "use with_int_arg for (I)I"
        );
        Self::create(program, &[])
    }

    pub fn with_int_arg(program: IntProgram, value: i32) -> Self {
        assert_eq!(
            program.entries.len(),
            1,
            "use SchedulerMachine for a multi-root program"
        );
        assert_eq!(
            program.methods[program.entry].parameters,
            [ValueType::Int],
            "use new for ()I"
        );
        Self::create(program, &[Value::Int(value)])
    }

    pub(super) fn step_lcdui(
        &mut self,
        current: usize,
        call: LcduiCall,
        pc: usize,
        owns_monitor: bool,
        context_id: Option<u64>,
        services: Option<&dyn SessionServiceHandler>,
    ) -> Step {
        let count = call.parameters().len() + usize::from(!call.is_static());
        let start = self.frames[current].stack.len() - count;
        let mut arguments = [Value::Null; MAX_ARGUMENT_SLOTS];
        arguments[..count].copy_from_slice(&self.frames[current].stack[start..]);
        if call == LcduiCall::Ui(ui::UiCall::ServiceRepaints) {
            match self.service_repaints_pending(&arguments[..count], context_id) {
                Ok(Some(canvas)) => {
                    let Some(context) = context_id.filter(|_| services.is_some()) else {
                        let reason = if context_id.is_none() {
                            ExecutionError::SchedulerContextRequired
                        } else {
                            ExecutionError::UnsupportedClassOperation
                        };
                        self.outcome = MachineOutcome::Failed(reason);
                        return Step::Failed(reason);
                    };
                    if let Err(reason) = self.queue_service_repaints(context, canvas) {
                        self.outcome = MachineOutcome::Failed(reason);
                        return Step::Failed(reason);
                    }
                    let frame = &mut self.frames[current];
                    frame.stack.truncate(start);
                    frame.position += 1;
                    return Step::Advanced { next_pc: self.pc() };
                }
                Ok(None) => {}
                Err(LcduiFault::Guest(exception)) => {
                    return self.throw_implicit_exception(exception, pc, owns_monitor);
                }
                Err(LcduiFault::Host(reason)) => {
                    self.outcome = MachineOutcome::Failed(reason);
                    return Step::Failed(reason);
                }
            }
        }
        let caller = self.program.methods[self.frames[current].method].owner;
        let result = match self.call_lcdui_with_services(
            call,
            &arguments[..count],
            context_id,
            caller,
            services,
        ) {
            Ok(result) => result,
            Err(LcduiFault::Guest(exception)) => {
                return self.throw_implicit_exception(exception, pc, owns_monitor);
            }
            Err(LcduiFault::Host(reason)) => {
                self.outcome = MachineOutcome::Failed(reason);
                return Step::Failed(reason);
            }
        };
        let frame = &mut self.frames[current];
        frame.stack.truncate(start);
        if let Some(result) = result {
            frame.stack.push(result);
        }
        frame.position += 1;
        Step::Advanced { next_pc: self.pc() }
    }

    pub(super) fn step_command(
        &mut self,
        current: usize,
        call: CommandCall,
        pc: usize,
        owns_monitor: bool,
    ) -> Step {
        let count = 1;
        let start = self.frames[current].stack.len() - count;
        let arguments = [self.frames[current].stack[start]];
        match self.call_command(call, &arguments) {
            Ok(Some(value)) => {
                let frame = &mut self.frames[current];
                frame.stack.truncate(start);
                frame.stack.push(value);
                frame.position += 1;
                Step::Advanced { next_pc: self.pc() }
            }
            Ok(None) => {
                self.outcome = MachineOutcome::Failed(ExecutionError::UnsupportedClassOperation);
                Step::Failed(ExecutionError::UnsupportedClassOperation)
            }
            Err(command::CommandFault::Guest(class)) => {
                self.throw_implicit_exception(class, pc, owns_monitor)
            }
            Err(command::CommandFault::Host(reason)) => {
                self.outcome = MachineOutcome::Failed(reason);
                Step::Failed(reason)
            }
        }
    }

    pub(super) fn create(program: IntProgram, arguments: &[Value]) -> Self {
        let frame = IntFrame::new(
            program.entry,
            &program.methods[program.entry],
            None,
            arguments,
            None,
        );
        let mut machine = Self::without_frames(program);
        machine.frames.push(frame);
        if let Err(reason) = print_stream::install_standard(&mut machine) {
            machine.outcome = MachineOutcome::Failed(reason);
        }
        machine
    }

    pub(super) fn without_frames(program: IntProgram) -> Self {
        Self::without_frames_with_heap_limits(program, MidletHeapLimits::default())
    }

    #[cfg(test)]
    pub(super) fn without_frames_with_object_record_limit(
        program: IntProgram,
        object_record_limit: usize,
    ) -> Self {
        Self::without_frames_with_heap_limits(program, test_heap_limits(object_record_limit))
    }

    pub(super) fn without_frames_with_heap_limits(
        program: IntProgram,
        heap_limits: MidletHeapLimits,
    ) -> Self {
        let has_synchronized_instance_methods =
            program.methods.iter().any(is_synchronized_instance);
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
        let incomplete_cleanup_always = uses_strings(&program)
            || string_buffer::uses(&program)
            || random::has_state_field(&program.fields)
            || uses_http
            || uses_byte_io
            || byte_input::uses(&program);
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
        Self {
            program,
            hot_methods,
            uses_media,
            uses_byte_io,
            incomplete_cleanup_always,
            call_site_flags,
            frames: Vec::new(),
            frame_scratch: Vec::new(),
            has_synchronized_instance_methods,
            exited_sync_receivers: Vec::new(),
            objects: Vec::new(),
            string_bytes: 0,
            string_buffer_bytes: 0,
            image_bytes: 0,
            fixed_array_bytes: 0,
            record_enumeration_count: 0,
            player_objects: Vec::new(),
            literal_string_ids: vec![None; literal_count],
            user_instance_field_slots_total: Some((0, 0)),
            heap_limits,
            next_object_id: 1,
            incomplete_scan_from: 1,
            incomplete_clean: true,
            ui: None,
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
            m3g_runtime: None,
            immediate_3d_renderer: None,
        }
    }

    pub(super) fn copy_array(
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

    pub(super) fn array_allocation_budget(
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

    pub(super) fn install_byte_array(
        &mut self,
        values: Vec<i8>,
    ) -> Result<ObjectId, ExecutionError> {
        self.install_array_body(
            ArrayKind::Byte,
            values.len(),
            ObjectBody::ByteArray(values.into_boxed_slice()),
        )
    }

    pub(super) fn install_int_array(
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

    pub(super) fn allocate_array(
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

    pub(super) fn allocate_object(&mut self, class: ClassId) -> Result<ObjectId, ExecutionError> {
        if self.objects.len() >= self.heap_limits.object_records {
            return Err(ExecutionError::ObjectLimitExceeded);
        }
        let info = self
            .program
            .class_environment
            .class(class)
            .ok_or(ExecutionError::UnsupportedClassOperation)?;
        let is_user_class = matches!(class, ClassId::User(_));
        let mut next_user_slots = self
            .user_instance_field_slots_total
            .and_then(|(len, total)| (len == self.objects.len()).then_some(total));
        if let Some(limit) = self.heap_limits.instance_field_slots {
            if is_user_class {
                let used = match next_user_slots {
                    Some(total) => total,
                    None => user_instance_field_slots(&self.objects)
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
        let mut fields = Vec::with_capacity(info.instance_layout.len());
        for field_id in &info.instance_layout {
            let field = self
                .program
                .fields
                .get(*field_id)
                .ok_or(ExecutionError::UnsupportedClassOperation)?;
            fields.push(default_value(field.value_type));
        }
        let id = self.available_object_id()?;
        let body =
            match form::storage_class(&self.program.class_environment, class).unwrap_or(class) {
                ClassId::String => ObjectBody::String {
                    value: JavaString::empty(),
                    interned: false,
                },
                ClassId::StringBuffer => {
                    ObjectBody::StringBuffer(string_buffer::State::uninitialized())
                }
                ClassId::List => ObjectBody::List(list::State {
                    fields,
                    ..Default::default()
                }),
                ClassId::Form => ObjectBody::Form(form::FormState {
                    fields,
                    ..Default::default()
                }),
                ClassId::StringItem => ObjectBody::StringItem(form::ItemState {
                    fields,
                    ..Default::default()
                }),
                ClassId::TextField => ObjectBody::TextField(form::TextFieldState {
                    item: form::ItemState {
                        fields,
                        ..Default::default()
                    },
                    ..Default::default()
                }),
                ClassId::ChoiceGroup => ObjectBody::ChoiceGroup(choice::ChoiceGroupState {
                    item: form::ItemState {
                        fields,
                        ..Default::default()
                    },
                    ..Default::default()
                }),
                ClassId::Alert => ObjectBody::Alert(alert::AlertState {
                    fields,
                    ..Default::default()
                }),
                _ => ObjectBody::Instance(fields),
            };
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

    pub fn frames(&self) -> &[IntFrame] {
        &self.frames
    }
    pub fn frame_pc(&self, depth: usize) -> Option<usize> {
        let frame = self.frames.get(depth)?;
        let method = &self.program.methods[frame.method];
        Some(
            method
                .instructions
                .get(frame.position)
                .map_or(method.code_len, |instruction| instruction.pc),
        )
    }
    /// Return the exact prepared method identity for a frame depth.
    pub fn frame_method_signature(&self, depth: usize) -> Option<(&[u8], &[u8])> {
        let frame = self.frames.get(depth)?;
        let method = &self.program.methods[frame.method];
        Some((&method.name, &method.descriptor))
    }
    pub fn frame_owner_name(&self, depth: usize) -> Option<&[u8]> {
        let frame = self.frames.get(depth)?;
        self.program
            .class_environment
            .class_name(self.program.methods.get(frame.method)?.owner)
    }
    pub fn method_owner_name(&self, method_id: usize) -> Option<&[u8]> {
        self.program
            .class_environment
            .class_name(self.program.methods.get(method_id)?.owner)
    }
    pub fn object_class_name(&self, id: ObjectId) -> Option<&[u8]> {
        let object = heap_object(&self.objects, id)?;
        self.program.class_environment.class_name(object.class)
    }
    pub fn pc(&self) -> usize {
        self.frame_pc(self.frames.len().saturating_sub(1))
            .unwrap_or_else(|| self.program.methods[self.program.entry].code_len)
    }
    pub fn operand_stack(&self) -> &[Value] {
        self.frames
            .last()
            .map_or(&[], |frame| frame.operand_stack())
    }
    pub fn locals(&self) -> &[Option<Value>] {
        self.frames.last().map_or(&[], |frame| frame.locals())
    }
    pub fn result(&self) -> Option<i32> {
        match self.outcome {
            MachineOutcome::Returned(value) => Some(value),
            MachineOutcome::Running
            | MachineOutcome::AwaitingHost
            | MachineOutcome::Failed(_)
            | MachineOutcome::Uncaught(_)
            | MachineOutcome::HostTerminated(_) => None,
        }
    }
    pub fn failure(&self) -> Option<ExecutionError> {
        match self.outcome {
            MachineOutcome::Failed(error) => Some(error),
            MachineOutcome::Running
            | MachineOutcome::AwaitingHost
            | MachineOutcome::Returned(_)
            | MachineOutcome::Uncaught(_)
            | MachineOutcome::HostTerminated(_) => None,
        }
    }
    /// Return the identity of an object that left the active frame chain uncaught.
    pub fn uncaught_exception(&self) -> Option<ObjectId> {
        match self.outcome {
            MachineOutcome::Uncaught(object) => Some(object),
            MachineOutcome::Running
            | MachineOutcome::AwaitingHost
            | MachineOutcome::Returned(_)
            | MachineOutcome::Failed(_)
            | MachineOutcome::HostTerminated(_) => None,
        }
    }
    pub fn host_terminal_outcome(&self) -> Option<HostTerminalOutcome> {
        match self.outcome {
            MachineOutcome::HostTerminated(outcome) => Some(outcome),
            _ => None,
        }
    }
    pub fn object_count(&self) -> usize {
        self.objects.len()
    }

    /// Bind callback authority using identities supplied by the embedding.
    /// A pending pure Echo call is returned for dispatch with its new token.
    pub fn bind_host<P: HostIdentityProvider>(
        &mut self,
        provider: &mut P,
    ) -> Result<Option<HostRequest>, HostBindingError> {
        match self.host_binding {
            HostBindingState::Bound { .. } => return Err(HostBindingError::AlreadyBound),
            HostBindingState::Retired => return Err(HostBindingError::Retired),
            HostBindingState::Unbound => {}
        }
        if !matches!(
            self.outcome,
            MachineOutcome::Running | MachineOutcome::AwaitingHost
        ) {
            return Err(HostBindingError::MachineNotRunning);
        }
        if self
            .pending_host_call
            .is_some_and(|call| call.operation == HostOperation::UnsupportedResource)
        {
            return Err(HostBindingError::UnsupportedPendingResource);
        }
        let owner = provider
            .reserve_owner()
            .map_err(|_| HostBindingError::IdentityUnavailable)?;
        let activation = provider
            .reserve_activation(owner)
            .map_err(|_| HostBindingError::IdentityUnavailable)?;
        self.host_binding = HostBindingState::Bound { owner, activation };
        Ok(self.pending_host_request())
    }

    /// Retire callback authority when the embedding stops or disposes a VM.
    /// The logical guest state is retained for inspection but cannot be rebound.
    pub fn retire_host(&mut self) -> Result<(), HostBindingError> {
        match self.host_binding {
            HostBindingState::Retired => Err(HostBindingError::Retired),
            HostBindingState::Unbound | HostBindingState::Bound { .. } => {
                self.host_binding = HostBindingState::Retired;
                Ok(())
            }
        }
    }

    /// Return the currently dispatchable request, if this machine has both a
    /// pending call and live callback authority.
    pub fn pending_host_request(&self) -> Option<HostRequest> {
        self.host_binding.request(self.pending_host_call?)
    }

    /// Deliver a controlled integer result for the current request. Echo is
    /// deterministic and only accepts the saved argument; the synthetic
    /// unsupported-resource hook has no deterministic result promise.
    pub fn complete_host_request(
        &mut self,
        token: HostToken,
        result: i32,
    ) -> Result<(), HostEventError> {
        let pending = self
            .pending_host_call
            .ok_or(HostEventError::NoPendingRequest)?;
        self.validate_host_token(token, pending)?;
        push_host_result(self.frames.last_mut(), &self.program, pending, result)?;
        self.pending_host_call = None;
        self.outcome = MachineOutcome::Running;
        Ok(())
    }

    pub fn fail_host_request(
        &mut self,
        token: HostToken,
        host_code: u16,
    ) -> Result<(), HostEventError> {
        let pending = self
            .pending_host_call
            .ok_or(HostEventError::NoPendingRequest)?;
        self.validate_host_token(token, pending)?;
        self.pending_host_call = None;
        self.outcome = MachineOutcome::HostTerminated(HostTerminalOutcome::Failed(host_code));
        Ok(())
    }

    pub fn cancel_host_request(&mut self, token: HostToken) -> Result<(), HostEventError> {
        let pending = self
            .pending_host_call
            .ok_or(HostEventError::NoPendingRequest)?;
        self.validate_host_token(token, pending)?;
        self.pending_host_call = None;
        self.outcome = MachineOutcome::HostTerminated(HostTerminalOutcome::Cancelled);
        Ok(())
    }

    pub(super) fn validate_host_token(
        &self,
        token: HostToken,
        pending: PendingHostCall,
    ) -> Result<(), HostEventError> {
        let HostBindingState::Bound { owner, activation } = self.host_binding else {
            return Err(HostEventError::NoCallbackAuthority);
        };
        let expected = HostToken {
            owner,
            activation,
            sequence: pending.sequence,
        };
        if token != expected {
            return Err(HostEventError::StaleToken);
        }
        Ok(())
    }

    /// Encode a bounded running state. Programs prepared from mutable parsed
    /// class models are intentionally executable but have no byte-bound image
    /// identity and therefore cannot be checkpointed.
    pub fn checkpoint(&self) -> Result<Vec<u8>, CheckpointError> {
        if self
            .pending_host_call
            .is_some_and(|call| call.operation == HostOperation::UnsupportedResource)
        {
            return Err(CheckpointError::UnsupportedWhileActive);
        }
        let identity = self
            .program
            .checkpoint_identity
            .as_ref()
            .ok_or(CheckpointError::UnboundProgram)?;
        validate_checkpoint_state(
            &self.program,
            identity,
            CheckpointState {
                static_fields: &self.static_fields,
                objects: &self.objects,
                frames: &self.frames,
                outcome: self.outcome,
                pending_host_call: self.pending_host_call,
                next_request_sequence: self.next_request_sequence,
            },
        )?;
        encode_checkpoint(self, identity)
    }

    /// Validate an image against this machine's immutable prepared program,
    /// build a complete candidate off to the side, then replace logical state
    /// in one commit. This convenience path restores only unbound images into
    /// unbound targets; host-aware restores use the identity-provider method.
    /// Every error leaves this machine unchanged.
    pub fn restore_checkpoint(&mut self, image: &[u8]) -> Result<(), CheckpointError> {
        self.restore_checkpoint_inner(image, None).map(|_| ())
    }

    /// Restore and reserve callback authority only after the complete candidate
    /// image has passed validation. A pending pure call is returned for
    /// dispatch under the new activation.
    pub fn restore_checkpoint_with_provider<P: HostIdentityProvider>(
        &mut self,
        image: &[u8],
        provider: &mut P,
    ) -> Result<Option<HostRequest>, CheckpointError> {
        self.restore_checkpoint_inner(image, Some(provider))
    }

    pub(super) fn restore_checkpoint_inner(
        &mut self,
        image: &[u8],
        provider: Option<&mut dyn HostIdentityProvider>,
    ) -> Result<Option<HostRequest>, CheckpointError> {
        // Target eligibility is checked before parsing or comparing the image
        // identity, so a live request is never displaced by an image.
        if self.outcome != MachineOutcome::Running || self.pending_host_call.is_some() {
            return Err(CheckpointError::BusyTarget);
        }
        if self.host_binding == HostBindingState::Retired {
            return Err(CheckpointError::TargetRetired);
        }
        let identity = self
            .program
            .checkpoint_identity
            .as_ref()
            .ok_or(CheckpointError::UnboundProgram)?;
        let candidate = decode_checkpoint(&self.program, identity, image)?;
        class_init::validate(
            &self.program,
            &candidate.class_initialization,
            [(0, candidate.frames.as_slice(), None)],
        )?;
        class_init::validate_static_fields(
            &self.program,
            &candidate.class_initialization,
            &candidate.static_fields,
        )?;
        validate_checkpoint_state(
            &self.program,
            identity,
            CheckpointState {
                static_fields: &candidate.static_fields,
                objects: &candidate.objects,
                frames: &candidate.frames,
                outcome: candidate.outcome,
                pending_host_call: candidate.pending_host_call,
                next_request_sequence: candidate.next_request_sequence,
            },
        )?;

        let new_binding = self
            .host_binding
            .for_restore(candidate.pending_host_call.is_some(), provider)?;

        self.static_fields = candidate.static_fields;
        self.class_initialization = candidate.class_initialization;
        self.refresh_class_init_flags();
        self.literal_string_ids.fill(None);
        self.user_instance_field_slots_total = None;
        self.frame_scratch.clear();
        self.exited_sync_receivers.clear();
        self.objects = candidate.objects;
        self.rebuild_heap_accounting();
        self.next_object_id = candidate.next_object_id;
        self.incomplete_scan_from = 1;
        self.incomplete_clean = false;
        self.frames = candidate.frames;
        self.pending_host_call = candidate.pending_host_call;
        self.next_request_sequence = candidate.next_request_sequence;
        self.outcome = candidate.outcome;
        self.host_binding = new_binding;
        self.host_object_scope = next_host_object_scope();
        Ok(self.pending_host_request())
    }

    pub(super) fn tracked_user_instance_field_slots(&self) -> Option<usize> {
        if let Some((len, total)) = self.user_instance_field_slots_total {
            if len == self.objects.len() {
                debug_assert_eq!(Some(total), user_instance_field_slots(&self.objects));
                return Some(total);
            }
        }
        user_instance_field_slots(&self.objects)
    }

    pub(super) fn record_non_user_heap_push(&mut self) {
        if let Some((len, _)) = &mut self.user_instance_field_slots_total {
            if *len + 1 == self.objects.len() {
                *len += 1;
            } else {
                self.user_instance_field_slots_total = None;
            }
        }
    }

    pub(super) fn push_non_user_object(&mut self, record: ObjectRecord) {
        let id = record.id;
        let complete = record.construction_complete;
        debug_assert!(!matches!(record.class, ClassId::User(_)));
        self.string_bytes += record.string_bytes();
        self.string_buffer_bytes += record.string_buffer_bytes();
        self.image_bytes += record.image_bytes();
        self.fixed_array_bytes += record.fixed_array_bytes();
        self.record_enumeration_count +=
            usize::from(matches!(record.body, ObjectBody::RecordEnumeration(_)));
        self.objects.push(record);
        self.consume_object_id(id);
        self.record_non_user_heap_push();
        if complete && self.incomplete_scan_from == id.0 {
            self.incomplete_scan_from = self.next_object_id;
        }
    }

    pub(super) fn advance_incomplete_scan_after_complete(&mut self, id: ObjectId) {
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

    pub(super) fn refresh_class_init_flags(&mut self) {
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

    pub(super) fn finish_exited_frame(&mut self, returning: IntFrame) {
        let method = &self.program.methods[returning.method];
        if self.has_synchronized_instance_methods && is_synchronized_instance(method) {
            if let Some(receiver) = returning.invocation_receiver {
                self.exited_sync_receivers.push(receiver);
            }
        }
        if self.incomplete_clean && self.incomplete_scan_from < self.next_object_id {
            // A normal constructor return either completes this receiver or
            // returns it to the still-live delegating constructor.
            let constructor_receiver = returning.invocation_receiver.filter(|_| method.constructor);
            let may_be_orphaned = |&value: &Value| match value {
                Value::Object(id) | Value::UninitializedObject(id)
                    if Some(id) == constructor_receiver =>
                {
                    false
                }
                _ => is_incomplete_value(&self.objects, value),
            };
            self.incomplete_clean = !returning
                .stack
                .iter()
                .chain(returning.locals.iter().flatten())
                .any(may_be_orphaned);
        }
        if self.frame_scratch.len() < 64
            && returning.stack.capacity() <= 256
            && returning.locals.capacity() <= 512
        {
            let mut stack = returning.stack;
            let mut locals = returning.locals;
            stack.clear();
            locals.clear();
            self.frame_scratch.push((stack, locals));
        }
    }

    pub(super) fn rebuild_heap_accounting(&mut self) {
        self.string_bytes = 0;
        self.string_buffer_bytes = 0;
        self.image_bytes = 0;
        self.fixed_array_bytes = 0;
        self.record_enumeration_count = 0;
        self.player_objects.clear();
        for object in &self.objects {
            self.string_bytes += object.string_bytes();
            self.string_buffer_bytes += object.string_buffer_bytes();
            self.image_bytes += object.image_bytes();
            self.fixed_array_bytes += object.fixed_array_bytes();
            match object.body {
                ObjectBody::Player(_) => self.player_objects.push(object.id),
                ObjectBody::RecordEnumeration(_) => self.record_enumeration_count += 1,
                _ => {}
            }
        }
    }

    /// Return the immutable logical creation trace for a completed Throwable.
    /// Object references and incomplete constructor chains have no trace view.
    pub fn throwable_trace(&self, id: ObjectId) -> Option<&[ThrowableTraceFrame]> {
        let object = heap_object(&self.objects, id)?;
        if !self.program.class_environment.is_throwable(object.class)
            || !object.construction_complete
        {
            return None;
        }
        object.throwable_trace.as_deref()
    }

    /// Inspect the completed throwable's detail message.
    pub fn throwable_message(&self, id: ObjectId) -> Option<Value> {
        let object = heap_object(&self.objects, id)?;
        if !self.program.class_environment.is_throwable(object.class)
            || !object.construction_complete
        {
            return None;
        }
        let field = self
            .program
            .class_environment
            .class(ClassId::Throwable)
            .and_then(|class| class.instance_layout.first())
            .map(|&id| &self.program.fields[id]);
        match field {
            Some(field) => object.instance_fields()?.get(field.slot).copied(),
            None => Some(Value::Null),
        }
    }

    /// Inspect a built-in exception's actual class name without exposing a guest `Class` API.
    pub fn exception_class_name(&self, id: ObjectId) -> Option<&'static str> {
        let object = heap_object(&self.objects, id)?;
        self.program
            .class_environment
            .is_throwable(object.class)
            .then(|| class_name(object.class))
            .flatten()
    }

    /// Read one admitted static field by its exact class-file signature.
    pub fn static_field(&self, name: &[u8], descriptor: &[u8]) -> Option<Value> {
        let field = self.program.fields.iter().find(|field| {
            field.is_static && field.name == name && field.descriptor == descriptor
        })?;
        self.static_fields.get(field.slot).copied()
    }

    pub fn static_field_for_class(
        &self,
        class_name: &[u8],
        name: &[u8],
        descriptor: &[u8],
    ) -> Option<Value> {
        let owner = self.program.class_environment.id_for_name(class_name)?;
        let field_id = self.program.class_environment.resolve_field(
            &self.program.fields,
            owner,
            name,
            descriptor,
        )?;
        let field = &self.program.fields[field_id];
        field
            .is_static
            .then(|| self.static_fields.get(field.slot).copied())
            .flatten()
    }

    /// Read one admitted instance field from a machine-owned guest object.
    pub fn instance_field(&self, id: ObjectId, name: &[u8], descriptor: &[u8]) -> Option<Value> {
        let object = heap_object(&self.objects, id)?;
        let mut current = Some(object.class);
        let field = loop {
            let class = current?;
            let info = self.program.class_environment.class(class)?;
            if let Some(field_id) = info.declared_fields.iter().find(|field_id| {
                let field = &self.program.fields[**field_id];
                !field.is_static && field.name == name && field.descriptor == descriptor
            }) {
                break &self.program.fields[*field_id];
            }
            current = info.superclass;
        };
        object.instance_fields()?.get(field.slot).copied()
    }

    pub fn instance_field_for_class(
        &self,
        id: ObjectId,
        class_name: &[u8],
        name: &[u8],
        descriptor: &[u8],
    ) -> Option<Value> {
        let object = heap_object(&self.objects, id)?;
        let owner = self.program.class_environment.id_for_name(class_name)?;
        if !self
            .program
            .class_environment
            .is_assignable(object.class, owner)
        {
            return None;
        }
        let field_id = self.program.class_environment.resolve_field(
            &self.program.fields,
            owner,
            name,
            descriptor,
        )?;
        let field = &self.program.fields[field_id];
        (!field.is_static)
            .then(|| object.instance_fields()?.get(field.slot).copied())
            .flatten()
    }

    /// Read the VM-owned CLDC Thread lifecycle value for a completed Thread.
    pub(super) fn thread_state(&self, id: ObjectId) -> Option<i32> {
        java_thread::state(&self.program, &self.objects, id)
    }

    /// Set the VM-owned CLDC Thread lifecycle value on a completed Thread.
    pub(super) fn set_thread_state(
        &mut self,
        id: ObjectId,
        state: i32,
    ) -> Result<(), ExecutionError> {
        java_thread::set_state(&self.program, &mut self.objects, id, state)
    }

    pub(super) fn creation_trace(&self, current_pc: usize) -> Vec<ThrowableTraceFrame> {
        self.creation_trace_from(self.frames.len(), current_pc)
    }

    pub(super) fn creation_trace_from(
        &self,
        depth: usize,
        current_pc: usize,
    ) -> Vec<ThrowableTraceFrame> {
        let frames = &self.frames[..depth];
        frames
            .iter()
            .enumerate()
            .map(|(index, frame)| ThrowableTraceFrame {
                method_id: frame.method,
                pc: frames.get(index + 1).map_or(current_pc, |callee| {
                    callee
                        .call_site_pc
                        .expect("suspended caller has an invocation PC")
                }),
            })
            .collect()
    }

    pub(super) fn throw_implicit_exception(
        &mut self,
        class: ClassId,
        fault_pc: usize,
        owns_monitor: bool,
    ) -> Step {
        if owns_monitor && self.exception_route(class, fault_pc).handler.is_none() {
            self.outcome = MachineOutcome::Failed(ExecutionError::UnsupportedMonitorTermination);
            return Step::Failed(ExecutionError::UnsupportedMonitorTermination);
        }
        if self.objects.len() >= self.heap_limits.object_records {
            self.outcome = MachineOutcome::Failed(ExecutionError::ObjectLimitExceeded);
            return Step::Failed(ExecutionError::ObjectLimitExceeded);
        }
        let trace = self.creation_trace(fault_pc).into_boxed_slice();
        let id = match self.allocate_object(class) {
            Ok(id) => id,
            Err(reason) => {
                self.outcome = MachineOutcome::Failed(reason);
                return Step::Failed(reason);
            }
        };
        let object = self.objects.last_mut().expect("just allocated exception");
        object.construction_complete = true;
        object.throwable_trace = Some(trace);
        self.dispatch_throw(id, fault_pc, owns_monitor)
    }

    pub(super) fn call_double_text(
        &mut self,
        call: DoubleTextCall,
        argument: Value,
    ) -> Result<Value, StringFault> {
        match call {
            DoubleTextCall::ParseDouble => {
                let source = self.string_value(argument)?;
                match double_text::parse(source.as_units())? {
                    Some(bits) => Ok(Value::Double(bits)),
                    None => Err(StringFault::Guest(ClassId::NumberFormatException)),
                }
            }
            DoubleTextCall::ToString => {
                let Value::Double(bits) = argument else {
                    return Err(ExecutionError::InvalidHeapState.into());
                };
                let units = double_text::format(bits)?;
                let string = JavaString::from_owned_units(units)?;
                self.allocate_string(string, false).map(Value::Object)
            }
        }
    }

    pub(super) fn call_float_text(&mut self, argument: Value) -> Result<Value, StringFault> {
        let Value::Float(bits) = argument else {
            return Err(ExecutionError::InvalidHeapState.into());
        };
        let units = double_text::format_float(bits)?;
        let value = JavaString::from_owned_units(units)?;
        self.allocate_string(value, false).map(Value::Object)
    }

    pub(super) fn call_scalar_bits(
        &self,
        call: ScalarBitsCall,
        argument: Value,
    ) -> Result<Value, ExecutionError> {
        match (call, argument) {
            (ScalarBitsCall::FloatToIntBits, Value::Float(bits)) => {
                let bits = if bits & 0x7f80_0000 == 0x7f80_0000 && bits & 0x007f_ffff != 0 {
                    0x7fc0_0000
                } else {
                    bits
                };
                Ok(Value::Int(bits as i32))
            }
            (ScalarBitsCall::IntBitsToFloat, Value::Int(bits)) => Ok(Value::Float(bits as u32)),
            (ScalarBitsCall::DoubleToLongBits, Value::Double(bits)) => {
                let bits = if bits & 0x7ff0_0000_0000_0000 == 0x7ff0_0000_0000_0000
                    && bits & 0x000f_ffff_ffff_ffff != 0
                {
                    0x7ff8_0000_0000_0000
                } else {
                    bits
                };
                Ok(Value::Long(bits as i64))
            }
            (ScalarBitsCall::LongBitsToDouble, Value::Long(bits)) => Ok(Value::Double(bits as u64)),
            _ => Err(ExecutionError::InvalidHeapState),
        }
    }

    pub(super) fn exception_route(
        &self,
        mut thrown_class: ClassId,
        mut throwing_pc: usize,
    ) -> class_init::ExceptionRoute {
        let mut wrapper = None;
        for frame_index in (0..self.frames.len()).rev() {
            let frame = &self.frames[frame_index];
            let method = &self.program.methods[frame.method];
            if frame_index == 0
                && class_init::entry_class(&self.program, frame).is_some_and(|class| {
                    self.class_initialization[&class] == class_init::Status::Erroneous
                        || self.frames.get(1).is_some_and(|child| {
                            self.program.class_environment.initializers.get(&class)
                                == Some(&child.method)
                        })
                })
            {
                break;
            }
            if let Some(handler_index) = method
                .exception_handlers
                .iter()
                .find(|handler| {
                    throwing_pc >= handler.start_pc
                        && throwing_pc < handler.end_pc
                        && handler.catch_class.is_none_or(|catch| {
                            self.program
                                .class_environment
                                .is_assignable(thrown_class, catch)
                        })
                })
                .map(|handler| handler.handler_index)
            {
                return class_init::ExceptionRoute {
                    handler: Some((frame_index, handler_index)),
                    wrapper,
                };
            }
            if class_init::initializer_fault_site(method, throwing_pc)
                && !self
                    .program
                    .class_environment
                    .is_assignable(thrown_class, ClassId::Error)
            {
                wrapper = Some((frame_index, throwing_pc));
                thrown_class = ClassId::Error;
            }
            if frame_index > 0 {
                throwing_pc = frame
                    .call_site_pc
                    .expect("suspended caller has an invocation PC");
            }
        }
        class_init::ExceptionRoute {
            handler: None,
            wrapper,
        }
    }

    pub(super) fn complete_unwound_guest_objects(&mut self, keep: usize) {
        let (retained, unwound) = self.frames.split_at(keep);
        for frame in unwound {
            if !frame.constructor_super_initialized
                || !self.program.methods[frame.method].constructor
            {
                continue;
            }
            let id = frame.invocation_receiver.expect("constructor receiver");
            if retained.iter().any(|frame| {
                frame.invocation_receiver == Some(id)
                    && self.program.methods[frame.method].constructor
            }) {
                continue;
            }
            let object = heap_object_mut(&mut self.objects, id).expect("live constructor receiver");
            if matches!(object.class, ClassId::User(_)) {
                // A superclass can publish its initialized view of this even
                // when a more derived constructor never returns. Preserve
                // that view without promoting any uninitialized caller aliases.
                object.construction_complete = true;
            }
        }
    }

    pub(super) fn dispatch_throw(
        &mut self,
        mut id: ObjectId,
        throwing_pc: usize,
        owns_monitor: bool,
    ) -> Step {
        let object = heap_object(&self.objects, id).expect("verified Throwable identity exists");
        debug_assert!(self.program.class_environment.is_throwable(object.class));
        let route = self.exception_route(object.class, throwing_pc);
        if route.handler.is_none() && owns_monitor {
            self.outcome = MachineOutcome::Failed(ExecutionError::UnsupportedMonitorTermination);
            return Step::Failed(ExecutionError::UnsupportedMonitorTermination);
        }
        if let Some((frame_index, pc)) = route.wrapper {
            // CLDC permits throwing the nearest supported Error superclass.
            let trace = self
                .creation_trace_from(frame_index + 1, pc)
                .into_boxed_slice();
            id = match self.allocate_object(ClassId::Error) {
                Ok(id) => id,
                Err(reason) => {
                    self.outcome = MachineOutcome::Failed(reason);
                    return Step::Failed(reason);
                }
            };
            let wrapper = self.objects.last_mut().expect("just allocated Error");
            wrapper.construction_complete = true;
            wrapper.throwable_trace = Some(trace);
        }
        let keep = route.handler.map_or(0, |(frame, _)| frame + 1);
        for frame_index in keep..self.frames.len() {
            if let Some(target) = rms_enumeration::callback_failure(self, &self.frames[frame_index])
            {
                rms_enumeration::callback_failed(self, target);
            }
        }
        self.complete_unwound_guest_objects(keep);
        class_init::fail_frames(
            &self.program,
            &mut self.class_initialization,
            &self.frames[keep..],
        );
        self.refresh_class_init_flags();
        if self.has_synchronized_instance_methods {
            for frame in &self.frames[keep..] {
                if is_synchronized_instance(&self.program.methods[frame.method]) {
                    if let Some(receiver) = frame.invocation_receiver {
                        self.exited_sync_receivers.push(receiver);
                    }
                }
            }
        }
        if let Some((frame_index, handler_index)) = route.handler {
            self.frames.truncate(frame_index + 1);
            let frame = self.frames.last_mut().expect("handler frame exists");
            frame.stack.clear();
            frame.stack.push(Value::Object(id));
            frame.position = handler_index;
            self.incomplete_clean = false;
            Step::Advanced { next_pc: self.pc() }
        } else {
            self.frames.clear();
            self.incomplete_clean = false;
            self.outcome = MachineOutcome::Uncaught(id);
            Step::Uncaught(id)
        }
    }

    pub(super) fn reader_skip_lock_is_initialized_constructor_receiver(
        &self,
        frame_index: usize,
        object_id: ObjectId,
    ) -> bool {
        let Some(frame) = self.frames.get(frame_index) else {
            return false;
        };
        let Some(method) = self.program.methods.get(frame.method) else {
            return false;
        };
        reader::generated_skip(method)
            && frame.locals.get(reader::SKIP_LOCK_LOCAL).copied().flatten()
                == Some(Value::Object(object_id))
            && self.frames.iter().any(|frame| {
                frame.invocation_receiver == Some(object_id)
                    && frame.constructor_super_initialized
                    && self
                        .program
                        .methods
                        .get(frame.method)
                        .is_some_and(|method| method.constructor)
            })
    }

    pub(super) fn monitor_operand_is_ready(
        &self,
        object: &ObjectRecord,
        frame_index: usize,
    ) -> bool {
        let method = &self.program.methods[self.frames[frame_index].method];
        object.construction_complete
            || matches!(object.class, ClassId::User(_))
            || (self
                .program
                .class_environment
                .is_assignable(object.class, ClassId::Random)
                && random::permits_incomplete_receiver(
                    method,
                    object.id,
                    &self.frames,
                    frame_index,
                ))
            || self.reader_skip_lock_is_initialized_constructor_receiver(frame_index, object.id)
    }

    pub(super) fn acquire_monitor(
        &mut self,
        frame_index: usize,
        object_id: ObjectId,
        context: &mut SchedulerInstructionContext<'_, '_>,
    ) -> Result<bool, ExecutionError> {
        let Some(object_index) = object_index(&self.objects, object_id) else {
            return Err(ExecutionError::InvalidMonitorState);
        };
        if !self.monitor_operand_is_ready(&self.objects[object_index], frame_index) {
            diagnostics::record_runtime_detail(format!(
                "acquire_monitor: operand {:?} (class={:?}) construction_complete={}",
                object_id,
                self.objects[object_index].class,
                self.objects[object_index].construction_complete
            ));
            return Err(ExecutionError::InvalidMonitorState);
        }
        let Some(monitor_slot) = context.monitors.get_mut(object_index) else {
            return Err(ExecutionError::InvalidMonitorState);
        };
        match monitor_slot {
            None => {
                *monitor_slot = Some(MonitorRecord {
                    owner_thread: Some(context.thread_id),
                    reentry_count: 1,
                    entry_queue: VecDeque::new(),
                });
                if let Err(pos) = context.active_monitors.binary_search(&object_index) {
                    context.active_monitors.insert(pos, object_index);
                }
            }
            Some(monitor) if monitor.owner_thread == Some(context.thread_id) => {
                monitor.reentry_count = monitor
                    .reentry_count
                    .checked_add(1)
                    .ok_or(ExecutionError::MonitorReentryLimitExceeded)?;
            }
            Some(monitor) if monitor.owner_thread.is_some() => {
                if monitor.entry_queue.contains(&context.thread_id)
                    || monitor.entry_queue.len() >= context.contexts.len()
                    || monitor.entry_queue.try_reserve(1).is_err()
                {
                    return Err(ExecutionError::MonitorQueueLimitExceeded);
                }
                monitor.entry_queue.push_back(context.thread_id);
                return Ok(false);
            }
            Some(monitor) if monitor.entry_queue.is_empty() => {
                monitor.owner_thread = Some(context.thread_id);
                monitor.reentry_count = 1;
            }
            Some(_) => return Err(ExecutionError::InvalidMonitorState),
        }
        Ok(true)
    }

    pub(super) fn synchronized_claim_count(&self, object_id: ObjectId) -> usize {
        self.frames
            .iter()
            .filter(|frame| {
                frame.invocation_receiver == Some(object_id)
                    && is_synchronized_instance(&self.program.methods[frame.method])
            })
            .count()
    }

    pub(super) fn step_monitor_instruction(
        &mut self,
        frame_index: usize,
        instruction: Instruction,
        context: &mut SchedulerInstructionContext<'_, '_>,
    ) -> Step {
        let Some(value) = self.frames[frame_index].stack.last().copied() else {
            unreachable!("verified monitor operand")
        };
        if value == Value::Null {
            return self.throw_implicit_exception(
                ClassId::NullPointerException,
                instruction.pc,
                context.owns_monitor,
            );
        }
        let Value::Object(object_id) = value else {
            unreachable!("verified monitor reference")
        };
        match instruction.op {
            Op::MonitorEnter => match self.acquire_monitor(frame_index, object_id, context) {
                Ok(true) => {}
                Ok(false) => return Step::MonitorBlocked(object_id),
                Err(reason) => {
                    self.outcome = MachineOutcome::Failed(reason);
                    return Step::Failed(reason);
                }
            },
            Op::MonitorExit => {
                let Some(object_index) = object_index(&self.objects, object_id) else {
                    self.outcome = MachineOutcome::Failed(ExecutionError::InvalidMonitorState);
                    return Step::Failed(ExecutionError::InvalidMonitorState);
                };
                if !self.monitor_operand_is_ready(&self.objects[object_index], frame_index) {
                    self.outcome = MachineOutcome::Failed(ExecutionError::InvalidMonitorState);
                    return Step::Failed(ExecutionError::InvalidMonitorState);
                }
                let Some(monitor_slot) = context.monitors.get_mut(object_index) else {
                    self.outcome = MachineOutcome::Failed(ExecutionError::InvalidMonitorState);
                    return Step::Failed(ExecutionError::InvalidMonitorState);
                };
                let Some(monitor) = monitor_slot.as_mut() else {
                    return self.throw_implicit_exception(
                        ClassId::IllegalMonitorStateException,
                        instruction.pc,
                        context.owns_monitor,
                    );
                };
                if monitor.owner_thread != Some(context.thread_id) {
                    return self.throw_implicit_exception(
                        ClassId::IllegalMonitorStateException,
                        instruction.pc,
                        context.owns_monitor,
                    );
                }
                let implicit_claims = self.synchronized_claim_count(object_id);
                if (monitor.reentry_count as usize) < implicit_claims {
                    self.outcome = MachineOutcome::Failed(ExecutionError::InvalidMonitorState);
                    return Step::Failed(ExecutionError::InvalidMonitorState);
                }
                if monitor.reentry_count as usize == implicit_claims {
                    return self.throw_implicit_exception(
                        ClassId::IllegalMonitorStateException,
                        instruction.pc,
                        context.owns_monitor,
                    );
                }
                if monitor.reentry_count > 1 {
                    monitor.reentry_count -= 1;
                } else {
                    monitor.owner_thread = None;
                    monitor.reentry_count = 0;
                }
            }
            _ => unreachable!("only monitor instructions use this path"),
        }

        let frame = &mut self.frames[frame_index];
        frame.stack.pop();
        frame.position += 1;
        Step::Advanced { next_pc: self.pc() }
    }

    /// Exactly one guest opcode, including call or return, is one step. No
    /// native Rust recursion is used for nested Java calls.
    pub fn step(&mut self) -> Step {
        self.step_with_reserved_frames(0)
    }

    pub(super) fn step_with_reserved_frames(&mut self, reserved_frames: usize) -> Step {
        let pressure = self
            .frames
            .last()
            .and_then(|frame| gc::allocation_need(self, frame, None))
            .is_some_and(|need| gc::under_pressure(self, need));
        if self.outcome == MachineOutcome::Running
            && (pressure || (!self.incomplete_clean && gc::incomplete_cleanup(self, &[])))
        {
            match self.plan_collection(&[], &[]) {
                Ok(plan) if plan.reclaimed > 0 && (pressure || plan.reclaims_incomplete) => {
                    let objects = plan.reclaimed;
                    self.apply_collection(plan, &mut [], None);
                    return Step::GarbageCollected { objects };
                }
                Ok(plan) => {
                    if !plan.reclaims_incomplete {
                        self.incomplete_clean = true;
                    }
                }
                Err(reason) => {
                    self.outcome = MachineOutcome::Failed(reason);
                    return Step::Failed(reason);
                }
            }
        }
        self.step_with_scheduler_context(reserved_frames, None)
    }

    pub(super) fn step_with_scheduler_context(
        &mut self,
        reserved_frames: usize,
        mut scheduler: Option<&mut SchedulerInstructionContext<'_, '_>>,
    ) -> Step {
        if !self.has_synchronized_instance_methods || scheduler.is_none() {
            if self.has_synchronized_instance_methods {
                self.exited_sync_receivers.clear();
            }
            return self.step_with_scheduler_context_inner(reserved_frames, scheduler);
        }
        self.exited_sync_receivers.clear();
        let result =
            self.step_with_scheduler_context_inner(reserved_frames, scheduler.as_deref_mut());
        if self.exited_sync_receivers.is_empty() {
            return result;
        }
        let context = scheduler.expect("synchronized-frame tracking requires scheduler context");
        let exited = std::mem::take(&mut self.exited_sync_receivers);
        for &receiver in &exited {
            let Some(object_index) = object_index(&self.objects, receiver) else {
                self.exited_sync_receivers = exited;
                self.outcome = MachineOutcome::Failed(ExecutionError::InvalidMonitorState);
                return Step::Failed(ExecutionError::InvalidMonitorState);
            };
            let Some(Some(monitor)) = context.monitors.get(object_index) else {
                diagnostics::record_runtime_detail(format!(
                    "exit_sync_frame: no monitor for receiver {:?} (thread={})",
                    receiver, context.thread_id
                ));
                self.exited_sync_receivers = exited;
                self.outcome = MachineOutcome::Failed(ExecutionError::InvalidMonitorState);
                return Step::Failed(ExecutionError::InvalidMonitorState);
            };
            let retained = self
                .frames
                .iter()
                .filter(|frame| {
                    frame.invocation_receiver == Some(receiver)
                        && is_synchronized_instance(&self.program.methods[frame.method])
                })
                .count();
            let exited_count = exited.iter().filter(|&&id| id == receiver).count();
            if monitor.owner_thread != Some(context.thread_id)
                || (monitor.reentry_count as usize) < retained + exited_count
            {
                diagnostics::record_runtime_detail(format!(
                    "exit_sync_frame: receiver {:?} owner={:?} reentry={} retained={} exited={} thread={}",
                    receiver,
                    monitor.owner_thread,
                    monitor.reentry_count,
                    retained,
                    exited_count,
                    context.thread_id
                ));
                self.exited_sync_receivers = exited;
                self.outcome = MachineOutcome::Failed(ExecutionError::InvalidMonitorState);
                return Step::Failed(ExecutionError::InvalidMonitorState);
            }
        }
        for &receiver in &exited {
            let Some(object_index) = object_index(&self.objects, receiver) else {
                self.exited_sync_receivers = exited;
                self.outcome = MachineOutcome::Failed(ExecutionError::InvalidMonitorState);
                return Step::Failed(ExecutionError::InvalidMonitorState);
            };
            let Some(Some(monitor)) = context.monitors.get_mut(object_index) else {
                self.exited_sync_receivers = exited;
                self.outcome = MachineOutcome::Failed(ExecutionError::InvalidMonitorState);
                return Step::Failed(ExecutionError::InvalidMonitorState);
            };
            if monitor.owner_thread != Some(context.thread_id) || monitor.reentry_count == 0 {
                self.exited_sync_receivers = exited;
                self.outcome = MachineOutcome::Failed(ExecutionError::InvalidMonitorState);
                return Step::Failed(ExecutionError::InvalidMonitorState);
            }
            if monitor.reentry_count == 1 {
                monitor.owner_thread = None;
                monitor.reentry_count = 0;
            } else {
                monitor.reentry_count -= 1;
            }
        }
        self.exited_sync_receivers = exited;
        result
    }

    pub(super) fn step_with_scheduler_context_inner(
        &mut self,
        reserved_frames: usize,
        mut scheduler: Option<&mut SchedulerInstructionContext<'_, '_>>,
    ) -> Step {
        match self.outcome {
            MachineOutcome::Running => {}
            MachineOutcome::AwaitingHost => return Step::AwaitingHost,
            MachineOutcome::Returned(value) => return Step::AlreadyReturned(value),
            MachineOutcome::Failed(error) => return Step::AlreadyFailed(error),
            MachineOutcome::Uncaught(object) => return Step::AlreadyUncaught(object),
            MachineOutcome::HostTerminated(outcome) => return Step::AlreadyHostTerminated(outcome),
        }
        let current = self.frames.len() - 1;
        let method_id = self.frames[current].method;
        let instruction =
            self.program.methods[method_id].instructions[self.frames[current].position].clone();
        if !self.has_pending_class_init
            && !self.has_erroneous_class_init
            && self.try_step_hot_op(current, instruction.op)
        {
            return Step::Advanced { next_pc: self.pc() };
        }
        if matches!(instruction.op, Op::ObjectMonitor(_)) {
            return self.throw_implicit_exception(
                ClassId::IllegalMonitorStateException,
                instruction.pc,
                false,
            );
        }
        if matches!(instruction.op, Op::MonitorEnter | Op::MonitorExit) {
            let Some(context) = scheduler.as_deref_mut() else {
                let method = &self.program.methods[method_id];
                let reader_skip_monitor = reader::generated_skip(method);
                if reader_skip_monitor
                    || string_buffer::generated(method)
                    || random::generated(method)
                    || vector::generated(method)
                    || hashtable::generated(method)
                {
                    let Some(value) = self.frames[current].stack.last().copied() else {
                        self.outcome = MachineOutcome::Failed(ExecutionError::InvalidMonitorState);
                        return Step::Failed(ExecutionError::InvalidMonitorState);
                    };
                    if value == Value::Null && reader_skip_monitor {
                        return self.throw_implicit_exception(
                            ClassId::NullPointerException,
                            instruction.pc,
                            false,
                        );
                    }
                    let Value::Object(id) = value else {
                        self.outcome = MachineOutcome::Failed(ExecutionError::InvalidMonitorState);
                        return Step::Failed(ExecutionError::InvalidMonitorState);
                    };
                    if !heap_object(&self.objects, id)
                        .is_some_and(|object| self.monitor_operand_is_ready(object, current))
                    {
                        self.outcome = MachineOutcome::Failed(ExecutionError::InvalidMonitorState);
                        return Step::Failed(ExecutionError::InvalidMonitorState);
                    }
                    let frame = &mut self.frames[current];
                    frame.stack.pop();
                    frame.position += 1;
                    return Step::Advanced { next_pc: self.pc() };
                }
                self.outcome = MachineOutcome::Failed(ExecutionError::SchedulerContextRequired);
                return Step::Failed(ExecutionError::SchedulerContextRequired);
            };
            return self.step_monitor_instruction(current, instruction, context);
        }
        let owns_monitor = scheduler
            .as_ref()
            .is_some_and(|context| context.owns_monitor);
        if self.has_pending_class_init || self.has_erroneous_class_init {
            let thread = scheduler.as_ref().map_or(0, |context| context.thread_id);
            let entry = class_init::entry_class(&self.program, &self.frames[current]);
            let active = class_init::operation_class(&self.program, instruction.op)
                .filter(|class| self.class_initialization.contains_key(class));
            for class in entry.into_iter().chain(active) {
                if let Some(step) = self.request_class_initialization(
                    class,
                    thread,
                    instruction.pc,
                    owns_monitor,
                    reserved_frames,
                ) {
                    return step;
                }
            }
        }
        if matches!(instruction.op, Op::InitializeClass(_)) {
            self.frames[current].position += 1;
            return Step::Advanced { next_pc: self.pc() };
        }
        if let Op::InitializeConstants(class) = instruction.op {
            for &field in &self
                .program
                .class_environment
                .class(class)
                .expect("linked class")
                .declared_fields
            {
                let field = &self.program.fields[field];
                if field.is_static
                    && matches!(field.constant_value, Some(FieldConstantValue::Primitive(_)))
                {
                    self.static_fields[field.slot] = field.initial_value();
                }
            }
            self.frames[current].position += 1;
            return Step::Advanced { next_pc: self.pc() };
        }
        if let Op::Call(target) = instruction.op {
            let callee = &self.program.methods[target];
            if !callee.is_static && !callee.constructor {
                self.outcome = MachineOutcome::Failed(ExecutionError::UnsupportedClassOperation);
                return Step::Failed(ExecutionError::UnsupportedClassOperation);
            }
            if let Some(call) = ui::builtin_call(&self.program.methods[target]) {
                let context_id = scheduler.as_ref().map(|context| context.thread_id);
                let services = scheduler.and_then(|context| context.session_services.as_deref());
                return self.step_lcdui(
                    current,
                    LcduiCall::Ui(call),
                    instruction.pc,
                    owns_monitor,
                    context_id,
                    services,
                );
            }
            if let Some(operation) = self.program.methods[target].native_hook {
                return self.begin_host_call(current, target, operation, instruction.pc);
            }
            if self.frames.len().saturating_add(reserved_frames) >= MAX_FRAMES {
                self.outcome = MachineOutcome::Failed(ExecutionError::CallDepthExceeded);
                return Step::Failed(ExecutionError::CallDepthExceeded);
            }
            let callee = &self.program.methods[target];
            let receiver_count = usize::from(callee.constructor);
            let argument_count = callee.parameters.len();
            let needed = receiver_count + argument_count;
            let start = self.frames[current]
                .stack
                .len()
                .checked_sub(needed)
                .expect("validated invocation stack");
            let receiver = if callee.constructor {
                Some(self.frames[current].stack[start])
            } else {
                None
            };
            if let Some(Value::UninitializedObject(id)) = receiver {
                let valid_receiver = heap_object(&self.objects, id).is_some_and(|object| {
                    !object.construction_complete
                        && self
                            .program
                            .class_environment
                            .is_assignable(object.class, callee.owner)
                });
                if !valid_receiver {
                    self.outcome =
                        MachineOutcome::Failed(ExecutionError::UnsupportedClassOperation);
                    return Step::Failed(ExecutionError::UnsupportedClassOperation);
                }
            } else if receiver.is_some() {
                self.outcome = MachineOutcome::Failed(ExecutionError::UnsupportedClassOperation);
                return Step::Failed(ExecutionError::UnsupportedClassOperation);
            }
            let arguments_start = start + receiver_count;
            if self.frames[current].stack[arguments_start..]
                .iter()
                .zip(&callee.parameters)
                .any(|(value, expected)| {
                    !runtime_value_assignable(
                        *value,
                        *expected,
                        &self.program.class_environment,
                        &self.objects,
                    )
                })
            {
                self.outcome = MachineOutcome::Failed(ExecutionError::UnsupportedClassOperation);
                return Step::Failed(ExecutionError::UnsupportedClassOperation);
            }
            let need_trace =
                callee.constructor && self.program.class_environment.is_throwable(callee.owner);
            let callee_owner = callee.owner;
            let trace_capture = if need_trace {
                let Some(Value::UninitializedObject(id)) = receiver else {
                    unreachable!("verified exception constructor receiver")
                };
                let object = heap_object(&self.objects, id)
                    .expect("exception constructor allocation exists");
                if object.class == callee_owner && object.throwable_trace.is_none() {
                    debug_assert!(!object.construction_complete);
                    Some((id, self.creation_trace(instruction.pc)))
                } else {
                    None
                }
            } else {
                None
            };
            let scratch = self.frame_scratch.pop();
            let callee_frame = IntFrame::new_with_scratch(
                target,
                &self.program.methods[target],
                receiver,
                &self.frames[current].stack[arguments_start..],
                Some(instruction.pc),
                scratch,
            );
            // No caller state changes until the depth/argument/frame preflight
            // and callee frame construction have succeeded.
            if let Some((id, trace)) = trace_capture {
                heap_object_mut(&mut self.objects, id)
                    .expect("live object")
                    .throwable_trace = Some(trace.into_boxed_slice());
            }
            self.frames[current].position += 1;
            self.frames[current].stack.truncate(start);
            self.frames.push(callee_frame);
            return Step::Advanced { next_pc: self.pc() };
        }
        if let Op::MidletNotify(notification, owner) = instruction.op {
            let receiver = self.frames[current]
                .stack
                .last()
                .copied()
                .expect("verified receiver");
            if receiver == Value::Null {
                return self.throw_implicit_exception(
                    ClassId::NullPointerException,
                    instruction.pc,
                    owns_monitor,
                );
            }
            let valid_receiver = match receiver {
                // Constructor launch reserves the sole admitted MIDlet as object 1.
                Value::Object(ObjectId(1)) => {
                    heap_object(&self.objects, ObjectId(1)).is_some_and(|object| {
                        self.program
                            .class_environment
                            .is_assignable(object.class, owner)
                            && self
                                .program
                                .class_environment
                                .is_class_assignable(object.class, ClassId::Midlet)
                    })
                }
                _ => false,
            };
            if !valid_receiver {
                self.outcome = MachineOutcome::Failed(ExecutionError::UnsupportedClassOperation);
                return Step::Failed(ExecutionError::UnsupportedClassOperation);
            }
            let result = scheduler
                .as_mut()
                .and_then(|context| context.session_services.as_deref_mut())
                .ok_or(ExecutionError::SessionServiceUnavailable)
                .and_then(|services| services.notify_midlet(notification));
            if let Err(error) = result {
                self.outcome = MachineOutcome::Failed(error);
                return Step::Failed(error);
            }
            self.frames[current].stack.pop();
            self.frames[current].position += 1;
            return Step::Advanced { next_pc: self.pc() };
        }
        if let Op::MidletAppProperty(owner) = instruction.op {
            let start = self.frames[current]
                .stack
                .len()
                .checked_sub(2)
                .expect("verified MIDlet.getAppProperty operands");
            let receiver = self.frames[current].stack[start];
            let key = self.frames[current].stack[start + 1];
            if receiver == Value::Null {
                return self.throw_implicit_exception(
                    ClassId::NullPointerException,
                    instruction.pc,
                    owns_monitor,
                );
            }
            let receiver_is_midlet = match receiver {
                Value::Object(id) => heap_object(&self.objects, id).is_some_and(|object| {
                    self.program
                        .class_environment
                        .is_assignable(object.class, owner)
                        && self
                            .program
                            .class_environment
                            .is_class_assignable(object.class, ClassId::Midlet)
                }),
                _ => false,
            };
            if !receiver_is_midlet {
                self.outcome = MachineOutcome::Failed(ExecutionError::InvalidHeapState);
                return Step::Failed(ExecutionError::InvalidHeapState);
            }
            if key == Value::Null {
                return self.throw_implicit_exception(
                    ClassId::NullPointerException,
                    instruction.pc,
                    owns_monitor,
                );
            }
            let property = match self.string_value(key) {
                Ok(key) => scheduler
                    .as_deref()
                    .and_then(|context| context.session_services.as_deref())
                    .ok_or(ExecutionError::SessionServiceUnavailable)
                    .and_then(|services| {
                        let Some(value) = services.app_property(key.as_units()) else {
                            return Ok(None);
                        };
                        let unit_count = value.encode_utf16().count();
                        let mut units = Vec::new();
                        units
                            .try_reserve_exact(unit_count)
                            .map_err(|_| ExecutionError::AllocationFailed)?;
                        units.extend(value.encode_utf16());
                        JavaString::from_owned_units(units)
                            .map(Some)
                            .map_err(|error| match error {
                                crate::class_library::string::StringError::AllocationFailed => {
                                    ExecutionError::AllocationFailed
                                }
                                crate::class_library::string::StringError::LimitExceeded => {
                                    ExecutionError::StringLimitExceeded
                                }
                                _ => ExecutionError::InvalidHeapState,
                            })
                    }),
                Err(StringFault::Guest(class)) => {
                    return self.throw_implicit_exception(class, instruction.pc, owns_monitor);
                }
                Err(StringFault::Host(reason)) => {
                    self.outcome = MachineOutcome::Failed(reason);
                    return Step::Failed(reason);
                }
            };
            let result = match property {
                Ok(Some(value)) => self.allocate_string(value, false).map(Value::Object),
                Ok(None) => Ok(Value::Null),
                Err(reason) => Err(StringFault::Host(reason)),
            };
            let value = match result {
                Ok(value) => value,
                Err(StringFault::Guest(class)) => {
                    return self.throw_implicit_exception(class, instruction.pc, owns_monitor);
                }
                Err(StringFault::Host(reason)) => {
                    self.outcome = MachineOutcome::Failed(reason);
                    return Step::Failed(reason);
                }
            };
            let frame = &mut self.frames[current];
            frame.stack.truncate(start);
            frame.stack.push(value);
            frame.position += 1;
            return Step::Advanced { next_pc: self.pc() };
        }
        if let Op::MidletPlatformRequest(owner) = instruction.op {
            let start = self.frames[current]
                .stack
                .len()
                .checked_sub(2)
                .expect("verified MIDlet.platformRequest operands");
            let receiver = self.frames[current].stack[start];
            let url = self.frames[current].stack[start + 1];
            if receiver == Value::Null {
                return self.throw_implicit_exception(
                    ClassId::NullPointerException,
                    instruction.pc,
                    owns_monitor,
                );
            }
            let receiver_is_midlet = match receiver {
                Value::Object(id) => heap_object(&self.objects, id).is_some_and(|object| {
                    self.program
                        .class_environment
                        .is_assignable(object.class, owner)
                        && self
                            .program
                            .class_environment
                            .is_class_assignable(object.class, ClassId::Midlet)
                }),
                _ => false,
            };
            if !receiver_is_midlet {
                self.outcome = MachineOutcome::Failed(ExecutionError::InvalidHeapState);
                return Step::Failed(ExecutionError::InvalidHeapState);
            }
            if url == Value::Null {
                return self.throw_implicit_exception(
                    ClassId::NullPointerException,
                    instruction.pc,
                    owns_monitor,
                );
            }
            let disposition = match self.string_value(url) {
                Ok(url) => scheduler
                    .as_mut()
                    .and_then(|context| context.session_services.as_deref_mut())
                    .ok_or(ExecutionError::SessionServiceUnavailable)
                    .and_then(|services| services.platform_request(url.as_units())),
                Err(StringFault::Guest(class)) => {
                    return self.throw_implicit_exception(class, instruction.pc, owns_monitor);
                }
                Err(StringFault::Host(reason)) => {
                    self.outcome = MachineOutcome::Failed(reason);
                    return Step::Failed(reason);
                }
            };
            let disposition = match disposition {
                Ok(Some(disposition)) => disposition,
                Ok(None) => {
                    return self.throw_implicit_exception(
                        ClassId::ConnectionNotFoundException,
                        instruction.pc,
                        owns_monitor,
                    );
                }
                Err(reason) => {
                    self.outcome = MachineOutcome::Failed(reason);
                    return Step::Failed(reason);
                }
            };
            let frame = &mut self.frames[current];
            frame.stack.truncate(start);
            frame.stack.push(Value::Int(i32::from(
                disposition == crate::session::PlatformRequestDisposition::AfterMidletExit,
            )));
            frame.position += 1;
            return Step::Advanced { next_pc: self.pc() };
        }
        if instruction.op == Op::GameCanvasInit {
            return match self.initialize_game_canvas(current) {
                Ok(()) => {
                    self.frames[current].position += 1;
                    Step::Advanced { next_pc: self.pc() }
                }
                Err(error) => {
                    self.outcome = MachineOutcome::Failed(error);
                    Step::Failed(error)
                }
            };
        }
        if let Op::GameCanvas(call) = instruction.op {
            return self.step_game_canvas(
                current,
                call,
                instruction.pc,
                owns_monitor,
                scheduler.as_ref().map(|c| c.thread_id),
            );
        }
        if let Op::LayerSpriteInit(init) = instruction.op {
            return layer_sprite::execute_init(self, current, init, instruction.pc, owns_monitor);
        }
        if let Op::LayerSprite(call) = instruction.op {
            return layer_sprite::execute_call(
                self,
                current,
                call,
                instruction.pc,
                owns_monitor,
                scheduler.as_ref().map(|context| context.thread_id),
            );
        }
        if let Op::Form(call) = instruction.op {
            return self.step_form(current, call, instruction.pc, owns_monitor);
        }
        if matches!(
            instruction.op,
            Op::TimerCall(_) | Op::TimerPoll | Op::TimerFinish
        ) {
            self.outcome = MachineOutcome::Failed(ExecutionError::SessionServiceUnavailable);
            return Step::Failed(ExecutionError::SessionServiceUnavailable);
        }
        if let Op::Media(call) = instruction.op {
            let services = scheduler
                .as_ref()
                .and_then(|context| context.session_services.as_deref());
            return self.step_media(current, call, instruction.pc, owns_monitor, services);
        }
        if let Op::ClassCall(call) = instruction.op {
            if call == ClassCall::NewInstance {
                return self.step_reflective_new(
                    current,
                    instruction.pc,
                    owns_monitor,
                    reserved_frames,
                );
            }
            let services = scheduler
                .as_ref()
                .and_then(|context| context.session_services.as_deref());
            return self.step_class(current, call, instruction.pc, owns_monitor, services);
        }
        if matches!(
            instruction.op,
            Op::ThrowableTraceLength | Op::ThrowableTraceFrame
        ) {
            return checked_exception::step_trace(self, current, instruction.op);
        }
        if let Op::RmsCall(call) = instruction.op {
            return self.step_rms(
                current,
                call,
                instruction.pc,
                owns_monitor,
                reserved_frames,
                scheduler,
            );
        }
        if let Op::RmsEnumeration(call) = instruction.op {
            return self.step_rms_enumeration(
                current,
                call,
                instruction.pc,
                owns_monitor,
                reserved_frames,
                scheduler,
            );
        }
        if instruction.op == Op::CurrentTimeMillis {
            let millis = scheduler
                .as_ref()
                .and_then(|context| context.session_services.as_deref())
                .and_then(SessionServiceHandler::current_time_millis);
            let Some(millis) = millis else {
                self.outcome = MachineOutcome::Failed(ExecutionError::SessionServiceUnavailable);
                return Step::Failed(ExecutionError::SessionServiceUnavailable);
            };
            let frame = &mut self.frames[current];
            frame.stack.push(Value::Long(millis));
            frame.position += 1;
            return Step::Advanced { next_pc: self.pc() };
        }
        if instruction.op == Op::SystemGc {
            let (contexts, monitors, active_monitors) =
                scheduler.map_or((&[][..], &mut [][..], None), |context| {
                    (
                        context.contexts,
                        &mut *context.monitors,
                        Some(&mut *context.active_monitors),
                    )
                });
            let plan = match self.plan_collection(contexts, monitors) {
                Ok(plan) => plan,
                Err(reason) => {
                    self.outcome = MachineOutcome::Failed(reason);
                    return Step::Failed(reason);
                }
            };
            if plan.reclaimed > 0 {
                self.apply_collection(plan, monitors, active_monitors);
            }
            self.frames[current].position += 1;
            return Step::Advanced { next_pc: self.pc() };
        }
        if let Op::NativeCall(id) = instruction.op {
            match natives::invoke(id, self, current) {
                Ok(result) => {
                    let frame = &mut self.frames[current];
                    if let Some(value) = result {
                        frame.stack.push(value);
                    }
                    frame.position += 1;
                    return Step::Advanced { next_pc: self.pc() };
                }
                Err(LcduiFault::Guest(class)) => {
                    let owns_monitor = scheduler.is_some();
                    return self.throw_implicit_exception(class, instruction.pc, owns_monitor);
                }
                Err(LcduiFault::Host(reason)) => {
                    self.outcome = MachineOutcome::Failed(reason);
                    return Step::Failed(reason);
                }
            }
        }
        if let Op::SessionCall(service) = instruction.op {
            let Some(context) = scheduler.as_mut() else {
                self.outcome = MachineOutcome::Failed(ExecutionError::SessionServiceUnavailable);
                return Step::Failed(ExecutionError::SessionServiceUnavailable);
            };
            let Some(handler) = context.session_services.as_deref_mut() else {
                self.outcome = MachineOutcome::Failed(ExecutionError::SessionServiceUnavailable);
                return Step::Failed(ExecutionError::SessionServiceUnavailable);
            };
            if service == SessionService::HostEcho {
                return self.register_host_call(current, HostOperation::Echo, instruction.pc);
            }
            let frame = &mut self.frames[current];
            let start = frame.stack.len() - service.argument_count();
            let mut arguments = [0; 3];
            for (argument, value) in arguments.iter_mut().zip(&frame.stack[start..]) {
                let Value::Int(value) = value else {
                    unreachable!("validated session service argument");
                };
                *argument = *value;
            }
            let (value, blocked) = match handler.call(service, arguments) {
                Ok(SessionCallOutcome::Returned(value)) => (value, None),
                Ok(SessionCallOutcome::DelayUntil(deadline)) => {
                    let sequence = *context.next_timer_sequence;
                    let Some(next) = sequence.checked_add(1) else {
                        self.outcome =
                            MachineOutcome::Failed(ExecutionError::SessionServiceRejected);
                        return Step::Failed(ExecutionError::SessionServiceRejected);
                    };
                    *context.next_timer_sequence = next;
                    (0, Some(Step::TimerBlocked { deadline, sequence }))
                }
                Err(reason) => {
                    self.outcome = MachineOutcome::Failed(reason);
                    return Step::Failed(reason);
                }
            };
            frame.stack.truncate(start);
            frame.stack.push(Value::Int(value));
            frame.position += 1;
            return blocked.unwrap_or_else(|| Step::Advanced { next_pc: self.pc() });
        }
        if let Op::CallInstance(site_id) = instruction.op {
            let (start, receiver, receiver_id, target) = {
                let Some(site) = self.program.call_sites.get(site_id) else {
                    self.outcome =
                        MachineOutcome::Failed(ExecutionError::UnsupportedClassOperation);
                    return Step::Failed(ExecutionError::UnsupportedClassOperation);
                };
                let needed = site.parameters.len() + 1;
                let start = self.frames[current]
                    .stack
                    .len()
                    .checked_sub(needed)
                    .expect("verified instance call stack");
                let receiver = self.frames[current].stack[start];
                let Value::Object(receiver_id) = receiver else {
                    if receiver == Value::Null {
                        return self.throw_implicit_exception(
                            ClassId::NullPointerException,
                            instruction.pc,
                            owns_monitor,
                        );
                    }
                    self.outcome =
                        MachineOutcome::Failed(ExecutionError::UnsupportedClassOperation);
                    return Step::Failed(ExecutionError::UnsupportedClassOperation);
                };
                let Some(object) = heap_object(&self.objects, receiver_id) else {
                    self.outcome =
                        MachineOutcome::Failed(ExecutionError::UnsupportedClassOperation);
                    return Step::Failed(ExecutionError::UnsupportedClassOperation);
                };
                let assignable = self
                    .program
                    .class_environment
                    .is_assignable(object.class, site.owner);
                let target = assignable
                    .then(|| resolve_instance_target(&self.program, site, object.class))
                    .flatten();
                let Some(target) = target else {
                    if site.kind == CallKind::Interface {
                        // CLDC 1.1 uses the nearest supported superclass of a linkage error.
                        return self.throw_implicit_exception(
                            ClassId::Error,
                            instruction.pc,
                            owns_monitor,
                        );
                    }
                    self.outcome =
                        MachineOutcome::Failed(ExecutionError::UnsupportedClassOperation);
                    return Step::Failed(ExecutionError::UnsupportedClassOperation);
                };
                let callee = &self.program.methods[target];
                let arguments = &self.frames[current].stack[start + 1..];
                if callee.is_static
                    || callee.constructor
                    || callee.name != site.name
                    || callee.descriptor != site.descriptor
                    || arguments.len() != callee.parameters.len()
                    || arguments
                        .iter()
                        .zip(&callee.parameters)
                        .any(|(value, expected)| {
                            !runtime_value_assignable(
                                *value,
                                *expected,
                                &self.program.class_environment,
                                &self.objects,
                            )
                        })
                {
                    self.outcome =
                        MachineOutcome::Failed(ExecutionError::UnsupportedClassOperation);
                    return Step::Failed(ExecutionError::UnsupportedClassOperation);
                }
                (start, receiver, receiver_id, target)
            };
            if let Some(call) = ui::builtin_call(&self.program.methods[target]) {
                let context_id = scheduler.as_ref().map(|context| context.thread_id);
                let services = scheduler.and_then(|context| context.session_services.as_deref());
                return self.step_lcdui(
                    current,
                    LcduiCall::Ui(call),
                    instruction.pc,
                    owns_monitor,
                    context_id,
                    services,
                );
            }
            if let Some(call) = byte_io::native_call(&self.program.methods[target]) {
                return self.step_byte_io(current, call, instruction.pc, owns_monitor);
            }
            if let Some(call) = http_connection::native_call(&self.program.methods[target]) {
                let services = scheduler
                    .as_mut()
                    .and_then(|context| context.reborrowed_session_services());
                return http_connection::step(
                    self,
                    call,
                    current,
                    instruction.pc,
                    owns_monitor,
                    services,
                );
            }
            if self.frames.len().saturating_add(reserved_frames) >= MAX_FRAMES {
                self.outcome = MachineOutcome::Failed(ExecutionError::CallDepthExceeded);
                return Step::Failed(ExecutionError::CallDepthExceeded);
            }
            if self.frames.try_reserve(1).is_err() {
                self.outcome = MachineOutcome::Failed(ExecutionError::AllocationFailed);
                return Step::Failed(ExecutionError::AllocationFailed);
            }
            if is_synchronized_instance(&self.program.methods[target]) {
                if let Some(context) = scheduler.as_deref_mut() {
                    match self.acquire_monitor(current, receiver_id, context) {
                        Ok(true) => {}
                        Ok(false) => return Step::MonitorBlocked(receiver_id),
                        Err(reason) => {
                            self.outcome = MachineOutcome::Failed(reason);
                            return Step::Failed(reason);
                        }
                    }
                }
            }
            let scratch = self.frame_scratch.pop();
            let callee_frame = IntFrame::new_with_scratch(
                target,
                &self.program.methods[target],
                Some(receiver),
                &self.frames[current].stack[start + 1..],
                Some(instruction.pc),
                scratch,
            );
            self.frames[current].position += 1;
            self.frames[current].stack.truncate(start);
            self.frames.push(callee_frame);
            return Step::Advanced { next_pc: self.pc() };
        }
        if instruction.op == Op::Throw {
            match self.frames[current]
                .stack
                .last()
                .copied()
                .expect("verified athrow operand")
            {
                Value::Null => {
                    return self.throw_implicit_exception(
                        ClassId::NullPointerException,
                        instruction.pc,
                        owns_monitor,
                    );
                }
                Value::Object(id) => return self.dispatch_throw(id, instruction.pc, owns_monitor),
                Value::Int(_)
                | Value::Long(_)
                | Value::Float(_)
                | Value::Double(_)
                | Value::UninitializedObject(_) => {
                    unreachable!("verified athrow operand")
                }
            }
        }
        if let Op::GetField(field_id, symbolic_owner) | Op::PutField(field_id, symbolic_owner) =
            instruction.op
        {
            let is_put = matches!(instruction.op, Op::PutField(..));
            let receiver_offset = 1 + usize::from(is_put);
            let receiver_index = self.frames[current].stack.len() - receiver_offset;
            let receiver_value = self.frames[current].stack[receiver_index];
            if receiver_value == Value::Null {
                return self.throw_implicit_exception(
                    ClassId::NullPointerException,
                    instruction.pc,
                    owns_monitor,
                );
            }
            let field = &self.program.fields[field_id];
            let (receiver_id, allow_uninitialized_this) = match receiver_value {
                Value::Object(id) => (id, false),
                Value::UninitializedObject(id)
                    if is_put
                        && self.program.methods[method_id].constructor
                        && self.frames[current].invocation_receiver == Some(id) =>
                {
                    (id, true)
                }
                _ => {
                    self.outcome =
                        MachineOutcome::Failed(ExecutionError::UnsupportedClassOperation);
                    return Step::Failed(ExecutionError::UnsupportedClassOperation);
                }
            };
            let Some(object_idx) = object_index(&self.objects, receiver_id) else {
                self.outcome = MachineOutcome::Failed(ExecutionError::UnsupportedClassOperation);
                return Step::Failed(ExecutionError::UnsupportedClassOperation);
            };
            let object_class = self.objects[object_idx].class;
            if allow_uninitialized_this && field.owner != object_class {
                self.outcome = MachineOutcome::Failed(ExecutionError::UnsupportedClassOperation);
                return Step::Failed(ExecutionError::UnsupportedClassOperation);
            }
            let valid_receiver = self
                .program
                .class_environment
                .is_assignable(object_class, symbolic_owner)
                && protected_field_receiver(
                    &self.program.class_environment,
                    field,
                    self.program.methods[method_id].owner,
                    object_class,
                );
            if !valid_receiver {
                self.outcome = MachineOutcome::Failed(ExecutionError::UnsupportedClassOperation);
                return Step::Failed(ExecutionError::UnsupportedClassOperation);
            }
            if is_put {
                let value = *self.frames[current]
                    .stack
                    .last()
                    .expect("verified field value");
                if !runtime_value_assignable(
                    value,
                    field.value_type,
                    &self.program.class_environment,
                    &self.objects,
                ) {
                    self.outcome =
                        MachineOutcome::Failed(ExecutionError::UnsupportedClassOperation);
                    return Step::Failed(ExecutionError::UnsupportedClassOperation);
                }
                let slot = field.slot;
                let normalized = field.normalize_store_value(value);
                let cell = &mut self.objects[object_idx]
                    .instance_fields_mut()
                    .expect("validated instance field")[slot];
                let previous = *cell;
                *cell = normalized;
                if self.incomplete_clean
                    && self.incomplete_scan_from < self.next_object_id
                    && is_incomplete_value(&self.objects, previous)
                {
                    self.incomplete_clean = false;
                }
                let frame = &mut self.frames[current];
                frame.stack.truncate(receiver_index);
                frame.position += 1;
            } else {
                let slot = field.slot;
                let value = self.objects[object_idx]
                    .instance_fields()
                    .expect("validated instance field")[slot];
                let frame = &mut self.frames[current];
                frame.stack[receiver_index] = value;
                frame.position += 1;
            }
            return Step::Advanced { next_pc: self.pc() };
        }
        if let Op::PutStatic(field_id) = instruction.op {
            let field = &self.program.fields[field_id];
            let value = *self.frames[current]
                .stack
                .last()
                .expect("verified static value");
            if !runtime_value_assignable(
                value,
                field.value_type,
                &self.program.class_environment,
                &self.objects,
            ) {
                self.outcome = MachineOutcome::Failed(ExecutionError::UnsupportedClassOperation);
                return Step::Failed(ExecutionError::UnsupportedClassOperation);
            }
        }
        if instruction.op == Op::ReturnReference {
            let method = &self.program.methods[method_id];
            let ReturnType::Reference(expected) = method.return_type else {
                self.outcome = MachineOutcome::Failed(ExecutionError::UnsupportedClassOperation);
                return Step::Failed(ExecutionError::UnsupportedClassOperation);
            };
            let value = *self.frames[current]
                .stack
                .last()
                .expect("verified reference return");
            if !runtime_value_assignable(
                value,
                ValueType::Reference(expected),
                &self.program.class_environment,
                &self.objects,
            ) {
                self.outcome = MachineOutcome::Failed(ExecutionError::UnsupportedClassOperation);
                return Step::Failed(ExecutionError::UnsupportedClassOperation);
            }
        }
        if matches!(
            instruction.op,
            Op::ReturnInt
                | Op::ReturnLong
                | Op::ReturnFloat
                | Op::ReturnDouble
                | Op::ReturnReference
        ) {
            if self.frames.len() == 1 && owns_monitor {
                self.outcome =
                    MachineOutcome::Failed(ExecutionError::UnsupportedMonitorTermination);
                return Step::Failed(ExecutionError::UnsupportedMonitorTermination);
            }
            let value = self.frames[current]
                .stack
                .pop()
                .expect("validated return value");
            let returning = self.frames.pop().expect("returned frame");
            self.finish_exited_frame(returning);
            if let Some(caller) = self.frames.last_mut() {
                caller.stack.push(value);
                return Step::Advanced { next_pc: self.pc() };
            }
            let Value::Int(value) = value else {
                unreachable!("the only entry method returns int")
            };
            self.outcome = MachineOutcome::Returned(value);
            return Step::Returned(value);
        }
        if instruction.op == Op::ReturnVoid {
            if self.frames.len() == 1 && owns_monitor {
                self.outcome =
                    MachineOutcome::Failed(ExecutionError::UnsupportedMonitorTermination);
                return Step::Failed(ExecutionError::UnsupportedMonitorTermination);
            }
            let active = &self.frames[current];
            let method = &self.program.methods[active.method];
            if method.constructor
                && self
                    .program
                    .class_environment
                    .class(method.owner)
                    .is_some_and(|info| info.superclass.is_some())
                && !active.constructor_super_initialized
            {
                self.outcome = MachineOutcome::Failed(ExecutionError::InvalidConstructorState);
                return Step::Failed(ExecutionError::InvalidConstructorState);
            }
            if method.owner == ClassId::Canvas && method.constructor {
                let id = active.invocation_receiver.expect("Canvas receiver");
                let Some(ui) = self.ui.as_mut() else {
                    self.outcome =
                        MachineOutcome::Failed(ExecutionError::UnsupportedClassOperation);
                    return Step::Failed(ExecutionError::UnsupportedClassOperation);
                };
                if ui.canvases.iter().any(|c| c.id == id) {
                    self.outcome = MachineOutcome::Failed(ExecutionError::InvalidConstructorState);
                    return Step::Failed(ExecutionError::InvalidConstructorState);
                }
                if ui.canvases.try_reserve(1).is_err() {
                    self.outcome = MachineOutcome::Failed(ExecutionError::AllocationFailed);
                    return Step::Failed(ExecutionError::AllocationFailed);
                }
                ui.canvases.push(ui::CanvasState::new(id));
            }
            let returning = self.frames.pop().expect("active frame");
            self.finish_class_initialization(&returning);
            let returning_method = returning.method;
            let returning_receiver = returning.invocation_receiver;
            self.finish_exited_frame(returning);
            let method = &self.program.methods[returning_method];
            if method.constructor {
                let id = returning_receiver
                    .expect("constructor frame retains original receiver identity");
                let returns_to_delegating_constructor = self.frames.last().is_some_and(|caller| {
                    let caller_method = &self.program.methods[caller.method];
                    caller_method.constructor
                        && caller.invocation_receiver == Some(id)
                        && self
                            .program
                            .class_environment
                            .is_constructor_delegation(caller_method.owner, method.owner)
                });
                if returns_to_delegating_constructor {
                    let caller = self
                        .frames
                        .last_mut()
                        .expect("superconstructor caller exists");
                    caller.constructor_super_initialized = true;
                    promote_frame_reference(caller, id);
                } else {
                    let object = heap_object_mut(&mut self.objects, id)
                        .expect("constructor receiver exists in heap");
                    debug_assert_eq!(object.class, method.owner);
                    debug_assert!(!object.construction_complete);
                    object.construction_complete = true;
                    self.advance_incomplete_scan_after_complete(id);
                    for frame in &mut self.frames {
                        promote_frame_reference(frame, id);
                    }
                }
            }
            return Step::Advanced { next_pc: self.pc() };
        }

        if matches!(
            instruction.op,
            Op::StringLiteral(_) | Op::StringCall(_) | Op::StringInit(_)
        ) {
            let result: Result<Option<Value>, StringFault> = match instruction.op {
                Op::StringLiteral(index) => {
                    let cached = self
                        .literal_string_ids
                        .get(index)
                        .and_then(|cached| *cached)
                        .filter(|&id| {
                            heap_object(&self.objects, id).is_some_and(|object| {
                                matches!(object.body, ObjectBody::String { interned: true, .. })
                            })
                        });
                    if let Some(id) = cached {
                        Ok(Some(Value::Object(id)))
                    } else {
                        let value = &self.program.string_literals[index];
                        let resolved = if let Some(id) = self.canonical_string(value.as_units()) {
                            Ok(id)
                        } else {
                            self.string_budget(value.as_units().len() * 2)
                                .and_then(|()| {
                                    JavaString::from_units(value.as_units())
                                        .map_err(StringFault::from)
                                })
                                .and_then(|v| self.allocate_string(v, true))
                        };
                        resolved.map(|id| {
                            if let Some(slot) = self.literal_string_ids.get_mut(index) {
                                *slot = Some(id);
                            }
                            Some(Value::Object(id))
                        })
                    }
                }
                Op::StringCall(call) => {
                    let count = call.argument_count();
                    let stack = &self.frames[current].stack;
                    let mut args = [Value::Null; 6];
                    args[..count].copy_from_slice(&stack[stack.len() - count..]);
                    self.call_string(call, &args[..count])
                }
                Op::StringInit(ctor) => self.initialize_string(current, ctor).map(|()| None),
                _ => unreachable!(),
            };
            let result = match result {
                Ok(value) => value,
                Err(StringFault::Guest(class)) => {
                    return self.throw_implicit_exception(class, instruction.pc, owns_monitor);
                }
                Err(StringFault::Host(reason)) => {
                    self.outcome = MachineOutcome::Failed(reason);
                    return Step::Failed(reason);
                }
            };
            let frame = &mut self.frames[current];
            if let Op::StringCall(call) = instruction.op {
                frame
                    .stack
                    .truncate(frame.stack.len() - call.argument_count());
            }
            if let Some(value) = result {
                frame.stack.push(value);
            }
            frame.position += 1;
            return Step::Advanced { next_pc: self.pc() };
        }
        if matches!(
            instruction.op,
            Op::VectorInit | Op::Vector(_) | Op::Hashtable(_)
        ) {
            let result = match instruction.op {
                Op::VectorInit => self.initialize_vector(current).map(|()| None),
                Op::Vector(call) => self.call_vector(current, call),
                Op::Hashtable(action) => self.call_hashtable(current, action),
                _ => unreachable!(),
            };
            match result {
                Ok(value) => {
                    let frame = &mut self.frames[current];
                    frame.stack.extend(value);
                    frame.position += 1;
                    return Step::Advanced { next_pc: self.pc() };
                }
                Err(StringFault::Guest(class)) => {
                    return self.throw_implicit_exception(class, instruction.pc, owns_monitor);
                }
                Err(StringFault::Host(reason)) => {
                    self.outcome = MachineOutcome::Failed(reason);
                    return Step::Failed(reason);
                }
            }
        }
        if let Op::StringBufferInit(constructor) = instruction.op {
            return match self.initialize_string_buffer(current, constructor) {
                Ok(()) => {
                    self.frames[current].position += 1;
                    Step::Advanced { next_pc: self.pc() }
                }
                Err(StringFault::Guest(class)) => {
                    self.throw_implicit_exception(class, instruction.pc, owns_monitor)
                }
                Err(StringFault::Host(reason)) => {
                    self.outcome = MachineOutcome::Failed(reason);
                    Step::Failed(reason)
                }
            };
        }
        if let Op::StringBuffer(call) = instruction.op {
            return self.step_string_buffer(
                current,
                call,
                instruction.pc,
                owns_monitor,
                scheduler.as_deref_mut(),
            );
        }
        if let Op::Random(primitive) = instruction.op {
            return self.step_random(current, primitive);
        }
        if let Op::SetBacklight(slot) = instruction.op {
            let frame = &mut self.frames[current];
            let stack = &mut frame.stack;
            let arguments = stack.len() - 2;
            let [Value::Int(light), Value::Int(level)] = stack[arguments..] else {
                unreachable!("verified DeviceControl.setLights operands");
            };
            if !device_control::valid_request(light, level) {
                return self.throw_implicit_exception(
                    ClassId::IllegalArgumentException,
                    instruction.pc,
                    owns_monitor,
                );
            }
            self.static_fields[slot] = Value::Int(level);
            stack.truncate(arguments);
            frame.position += 1;
            return Step::Advanced { next_pc: self.pc() };
        }
        if instruction.op == Op::RandomBoundCheck {
            return self.step_random_bound_check(current, instruction.pc, owns_monitor);
        }
        if matches!(
            instruction.op,
            Op::DoubleText(_)
                | Op::FloatText(_)
                | Op::ScalarBits(_)
                | Op::BoxedIntegral(_)
                | Op::SystemCall(_)
        ) {
            let stack = &self.frames[current].stack;
            let count = match instruction.op {
                Op::BoxedIntegral(call) => call.arguments().len(),
                _ => 1,
            };
            let start = stack.len() - count;
            let mut arguments = [Value::Null; 2];
            arguments[..count].copy_from_slice(&stack[start..]);
            let result = match instruction.op {
                Op::DoubleText(call) => self.call_double_text(call, arguments[0]).map(Some),
                Op::FloatText(_) => self.call_float_text(arguments[0]).map(Some),
                Op::ScalarBits(call) => self
                    .call_scalar_bits(call, arguments[0])
                    .map(Some)
                    .map_err(StringFault::Host),
                Op::BoxedIntegral(call) => self
                    .call_boxed_integral(call, &arguments[..count])
                    .map(Some),
                Op::SystemCall(call) => self.call_system(
                    call,
                    arguments[0],
                    scheduler
                        .as_ref()
                        .and_then(|context| context.session_services.as_deref()),
                ),
                _ => unreachable!(),
            };
            let value = match result {
                Ok(value) => value,
                Err(StringFault::Guest(class)) => {
                    return self.throw_implicit_exception(class, instruction.pc, owns_monitor);
                }
                Err(StringFault::Host(reason)) => {
                    self.outcome = MachineOutcome::Failed(reason);
                    return Step::Failed(reason);
                }
            };
            let frame = &mut self.frames[current];
            frame.stack.truncate(start);
            if let Some(value) = value {
                frame.stack.push(value);
            }
            frame.position += 1;
            return Step::Advanced { next_pc: self.pc() };
        }
        if let Op::CommandInit(constructor) = instruction.op {
            match self.initialize_command(current, constructor) {
                Ok(()) => {
                    self.frames[current].position += 1;
                    return Step::Advanced { next_pc: self.pc() };
                }
                Err(command::CommandFault::Guest(class)) => {
                    return self.throw_implicit_exception(class, instruction.pc, owns_monitor);
                }
                Err(command::CommandFault::Host(reason)) => {
                    self.outcome = MachineOutcome::Failed(reason);
                    return Step::Failed(reason);
                }
            }
        }
        if let Op::CommandCall(call) = instruction.op {
            return self.step_command(current, call, instruction.pc, owns_monitor);
        }
        if let Op::ByteIo(call) = instruction.op {
            return self.step_byte_io(current, call, instruction.pc, owns_monitor);
        }
        if let Op::HttpCall(call) = instruction.op {
            let services = scheduler
                .as_mut()
                .and_then(|context| context.reborrowed_session_services());
            return http_connection::step(
                self,
                call,
                current,
                instruction.pc,
                owns_monitor,
                services,
            );
        }
        if matches!(
            instruction.op,
            Op::DataInputDecode(_) | Op::DataOutputEncode(_) | Op::PrintEncode(_)
        ) {
            let value = *self.frames[current]
                .stack
                .last()
                .expect("validated decode argument");
            let conversion = match instruction.op {
                Op::DataInputDecode(kind) => self.decode_data_input(kind, value),
                Op::DataOutputEncode(kind) => self.encode_data_output(kind, value),
                Op::PrintEncode(kind) => self.encode_print(kind, value),
                _ => unreachable!(),
            };
            match conversion {
                Ok(decoded) => {
                    let frame = &mut self.frames[current];
                    *frame.stack.last_mut().unwrap() = decoded;
                    frame.position += 1;
                    return Step::Advanced { next_pc: self.pc() };
                }
                Err(StringFault::Guest(class)) => {
                    return self.throw_implicit_exception(class, instruction.pc, owns_monitor);
                }
                Err(StringFault::Host(reason)) => {
                    self.outcome = MachineOutcome::Failed(reason);
                    return Step::Failed(reason);
                }
            }
        }
        let io_init = match instruction.op {
            Op::ByteIoInit(kind) => Some(self.initialize_byte_io(current, kind)),
            Op::ByteInputInit(kind) => Some(self.initialize_byte_input(current, kind)),
            _ => None,
        };
        if let Some(result) = io_init {
            match result {
                Ok(()) => {
                    self.frames[current].position += 1;
                    return Step::Advanced { next_pc: self.pc() };
                }
                Err(IoFault::Guest(class)) => {
                    return self.throw_implicit_exception(class, instruction.pc, owns_monitor);
                }
                Err(IoFault::Host(reason)) => {
                    self.outcome = MachineOutcome::Failed(reason);
                    return Step::Failed(reason);
                }
            }
        }
        if let Op::ThreadInit(constructor) = instruction.op {
            let Some(receiver) = self.frames[current].invocation_receiver else {
                self.outcome = MachineOutcome::Failed(ExecutionError::InvalidConstructorState);
                return Step::Failed(ExecutionError::InvalidConstructorState);
            };
            let target = if matches!(
                constructor,
                ThreadConstructor::Runnable | ThreadConstructor::RunnableNamed
            ) {
                match self.frames[current].locals.get(1).copied().flatten() {
                    Some(target) => target,
                    None => {
                        self.outcome =
                            MachineOutcome::Failed(ExecutionError::InvalidConstructorState);
                        return Step::Failed(ExecutionError::InvalidConstructorState);
                    }
                }
            } else {
                Value::Null
            };
            let name = match constructor {
                ThreadConstructor::Named => self.frames[current]
                    .locals
                    .get(1)
                    .copied()
                    .flatten()
                    .unwrap_or(Value::Null),
                ThreadConstructor::RunnableNamed => self.frames[current]
                    .locals
                    .get(2)
                    .copied()
                    .flatten()
                    .unwrap_or(Value::Null),
                ThreadConstructor::Default | ThreadConstructor::Runnable => Value::Null,
            };
            let creator_priority = scheduler
                .as_ref()
                .and_then(|context| context.current_thread)
                .and_then(|id| java_thread::priority(&self.program, &self.objects, id))
                .unwrap_or(java_thread::NORM_PRIORITY);
            match java_thread::initialize(
                &self.program,
                &mut self.objects,
                receiver,
                constructor,
                target,
                name,
                creator_priority,
            ) {
                Ok(()) => {
                    self.frames[current].position += 1;
                    return Step::Advanced { next_pc: self.pc() };
                }
                Err(reason) => {
                    self.outcome = MachineOutcome::Failed(reason);
                    return Step::Failed(reason);
                }
            }
        }
        if let Op::JavaThread(call) = instruction.op {
            use java_thread::ThreadCall::{GetName, GetPriority, IsAlive, SetName, SetPriority};
            let frame = &self.frames[current];
            let start =
                frame.stack.len() - call.parameters().len() - usize::from(!call.is_static());
            let result: Result<Option<Value>, ExecutionError> = match call {
                IsAlive => java_thread::is_alive(&self.program, &self.objects, frame.stack[start])
                    .map(|alive| Some(Value::Int(alive))),
                GetPriority => {
                    let Value::Object(id) = frame.stack[start] else {
                        unreachable!("verified Thread receiver");
                    };
                    java_thread::priority(&self.program, &self.objects, id)
                        .map(|priority| Some(Value::Int(priority)))
                        .ok_or(ExecutionError::InvalidHeapState)
                }
                SetPriority => {
                    let [Value::Object(id), Value::Int(value)] = frame.stack[start..] else {
                        unreachable!("verified Thread receiver and priority");
                    };
                    if !java_thread::valid_priority(value) {
                        return self.throw_implicit_exception(
                            ClassId::IllegalArgumentException,
                            instruction.pc,
                            owns_monitor,
                        );
                    }
                    java_thread::set_priority(&self.program, &mut self.objects, id, value)
                        .map(|()| None)
                }
                GetName => {
                    let Value::Object(id) = frame.stack[start] else {
                        unreachable!("verified Thread receiver");
                    };
                    match java_thread::thread_name(&self.program, &self.objects, id) {
                        Ok(Some(name_id)) => Ok(Some(Value::Object(name_id))),
                        Ok(None) => {
                            const DEFAULT_NAME: [u16; 6] = [
                                b'T' as u16,
                                b'h' as u16,
                                b'r' as u16,
                                b'e' as u16,
                                b'a' as u16,
                                b'd' as u16,
                            ];
                            let cached = self.canonical_string(&DEFAULT_NAME);
                            let allocated = match cached {
                                Some(id) => Ok(id),
                                None => {
                                    let text = JavaString::from_units(&DEFAULT_NAME)
                                        .map_err(|_| ExecutionError::InvalidHeapState);
                                    match text {
                                        Ok(text) => self.allocate_string(text, true).map_err(
                                            |err| match err {
                                                StringFault::Host(host) => host,
                                                StringFault::Guest(_) => {
                                                    ExecutionError::InvalidHeapState
                                                }
                                            },
                                        ),
                                        Err(err) => Err(err),
                                    }
                                }
                            };
                            allocated.and_then(|name_id| {
                                java_thread::set_thread_name(
                                    &self.program,
                                    &mut self.objects,
                                    id,
                                    name_id,
                                )?;
                                Ok(Some(Value::Object(name_id)))
                            })
                        }
                        Err(err) => Err(err),
                    }
                }
                SetName => {
                    let [Value::Object(id), value] = frame.stack[start..] else {
                        unreachable!("verified Thread receiver and name");
                    };
                    let Value::Object(name_id) = value else {
                        return self.throw_implicit_exception(
                            ClassId::NullPointerException,
                            instruction.pc,
                            owns_monitor,
                        );
                    };
                    java_thread::set_thread_name(&self.program, &mut self.objects, id, name_id)
                        .map(|()| None)
                }
                _ => Err(if scheduler.is_none() {
                    ExecutionError::SchedulerContextRequired
                } else {
                    ExecutionError::UnsupportedClassOperation
                }),
            };
            return match result {
                Ok(result) => {
                    let frame = &mut self.frames[current];
                    frame.stack.truncate(start);
                    frame.stack.extend(result);
                    frame.position += 1;
                    Step::Advanced { next_pc: self.pc() }
                }
                Err(reason) => {
                    self.outcome = MachineOutcome::Failed(reason);
                    Step::Failed(reason)
                }
            };
        }
        if let Op::Lcdui(call) = instruction.op {
            let context_id = scheduler.as_ref().map(|context| context.thread_id);
            let services = scheduler.and_then(|context| context.session_services.as_deref());
            return self.step_lcdui(
                current,
                call,
                instruction.pc,
                owns_monitor,
                context_id,
                services,
            );
        }
        if instruction.op == Op::ArrayCopy {
            let start = self.frames[current].stack.len() - 5;
            let operands = &self.frames[current].stack[start..];
            let (Value::Int(source_offset), Value::Int(destination_offset), Value::Int(length)) =
                (operands[1], operands[3], operands[4])
            else {
                unreachable!("verified arraycopy integer arguments")
            };
            if let Err(exception) = self.copy_array(
                operands[0],
                source_offset,
                operands[2],
                destination_offset,
                length,
            ) {
                return self.throw_implicit_exception(exception, instruction.pc, owns_monitor);
            }
            let frame = &mut self.frames[current];
            frame.stack.truncate(start);
            frame.position += 1;
            return Step::Advanced { next_pc: self.pc() };
        }
        let zero_divisor = match instruction.op {
            Op::Divide | Op::Remainder => self.frames[current].stack.last() == Some(&Value::Int(0)),
            Op::DivideLong | Op::RemainderLong => {
                self.frames[current].stack.last() == Some(&Value::Long(0))
            }
            _ => false,
        };
        if zero_divisor {
            return self.throw_implicit_exception(
                ClassId::ArithmeticException,
                instruction.pc,
                owns_monitor,
            );
        }
        if let Op::CheckCast(target) | Op::InstanceOf(target) = instruction.op {
            let value = *self.frames[current]
                .stack
                .last()
                .expect("verified reference operand");
            let is_instance = match value {
                Value::Null => false,
                Value::Object(id) => {
                    let Some(object) = heap_object(&self.objects, id) else {
                        self.outcome =
                            MachineOutcome::Failed(ExecutionError::UnsupportedClassOperation);
                        return Step::Failed(ExecutionError::UnsupportedClassOperation);
                    };
                    self.program
                        .class_environment
                        .is_assignable(object.class, target)
                }
                _ => {
                    self.outcome =
                        MachineOutcome::Failed(ExecutionError::UnsupportedClassOperation);
                    return Step::Failed(ExecutionError::UnsupportedClassOperation);
                }
            };
            if matches!(instruction.op, Op::CheckCast(_)) {
                if value != Value::Null && !is_instance {
                    return self.throw_implicit_exception(
                        ClassId::ClassCastException,
                        instruction.pc,
                        owns_monitor,
                    );
                }
            } else {
                *self.frames[current]
                    .stack
                    .last_mut()
                    .expect("verified reference operand") = Value::Int(i32::from(is_instance));
            }
            self.frames[current].position += 1;
            return Step::Advanced { next_pc: self.pc() };
        }
        if let Op::NewMultiArray { class, dimensions } = instruction.op {
            let dimensions = usize::from(dimensions);
            match self.allocate_multi_array(current, class, dimensions) {
                Ok(Some(id)) => {
                    let frame = &mut self.frames[current];
                    frame.stack.truncate(frame.stack.len() - dimensions);
                    frame.stack.push(Value::Object(id));
                    frame.position += 1;
                    return Step::Advanced { next_pc: self.pc() };
                }
                Ok(None) => {
                    return self.throw_implicit_exception(
                        ClassId::NegativeArraySizeException,
                        instruction.pc,
                        owns_monitor,
                    );
                }
                Err(reason) => {
                    self.outcome = MachineOutcome::Failed(reason);
                    return Step::Failed(reason);
                }
            }
        }
        let array_to_allocate = match instruction.op {
            Op::NewArray(kind) => Some(kind.class()),
            Op::NewTypedArray(class) => Some(class),
            _ => None,
        };
        if let Some(class) = array_to_allocate {
            let Some(Value::Int(length)) = self.frames[current].stack.last().copied() else {
                unreachable!("verified array size")
            };
            if length < 0 {
                return self.throw_implicit_exception(
                    ClassId::NegativeArraySizeException,
                    instruction.pc,
                    owns_monitor,
                );
            }
            let id = match self.allocate_array(class, length as usize) {
                Ok(id) => id,
                Err(reason) => {
                    self.outcome = MachineOutcome::Failed(reason);
                    return Step::Failed(reason);
                }
            };
            let frame = &mut self.frames[current];
            *frame.stack.last_mut().expect("verified array size") = Value::Object(id);
            frame.position += 1;
            return Step::Advanced { next_pc: self.pc() };
        }
        if matches!(instruction.op, Op::ArrayLength | Op::ArrayLoad(_)) {
            let frame = &mut self.frames[current];
            if let Err(class) = array_access::read(&self.objects, &mut frame.stack, instruction.op)
            {
                return self.throw_implicit_exception(class, instruction.pc, owns_monitor);
            }
            frame.position += 1;
            return Step::Advanced { next_pc: self.pc() };
        }
        if let Op::ArrayStore(kind) = instruction.op {
            if kind != ArrayKind::Reference {
                let frame = &mut self.frames[current];
                if let Err(class) =
                    array_access::store_primitive(&mut self.objects, &mut frame.stack, kind)
                {
                    return self.throw_implicit_exception(class, instruction.pc, owns_monitor);
                }
                frame.position += 1;
                return Step::Advanced { next_pc: self.pc() };
            }
            let start = self.frames[current].stack.len() - 3;
            let id = match self.frames[current].stack[start] {
                Value::Object(id) => id,
                Value::Null => {
                    return self.throw_implicit_exception(
                        ClassId::NullPointerException,
                        instruction.pc,
                        owns_monitor,
                    );
                }
                _ => unreachable!("verified array reference"),
            };
            let object_index = object_index(&self.objects, id).expect("live array");
            let object = &self.objects[object_index];
            let length = object.array_len().expect("verified array body");
            let Value::Int(index) = self.frames[current].stack[start + 1] else {
                unreachable!("verified array index");
            };
            let index = index as usize;
            if index >= length {
                return self.throw_implicit_exception(
                    ClassId::ArrayIndexOutOfBoundsException,
                    instruction.pc,
                    owns_monitor,
                );
            }
            let reference = self.frames[current].stack[start + 2];
            let component = self
                .program
                .class_environment
                .reference_component(object.class)
                .expect("verified reference array");
            if !runtime_value_assignable(
                reference,
                ValueType::Reference(component),
                &self.program.class_environment,
                &self.objects,
            ) {
                return self.throw_implicit_exception(
                    ClassId::ArrayStoreException,
                    instruction.pc,
                    owns_monitor,
                );
            }
            let value = match reference {
                Value::Null => ObjectId(0),
                Value::Object(id) => id,
                _ => unreachable!("verified reference array store"),
            };
            let ObjectBody::ReferenceArray(values) = &mut self.objects[object_index].body else {
                unreachable!("verified reference array")
            };
            let previous = values[index];
            values[index] = value;
            if self.incomplete_clean
                && self.incomplete_scan_from < self.next_object_id
                && previous.0 != 0
                && heap_object(&self.objects, previous)
                    .is_some_and(|object| !object.construction_complete)
            {
                self.incomplete_clean = false;
            }
            let frame = &mut self.frames[current];
            frame.stack.truncate(start);
            frame.position += 1;
            return Step::Advanced { next_pc: self.pc() };
        }

        if let Op::AllocateObject(class) = instruction.op {
            let was_clean = self.incomplete_clean;
            let id = match self.allocate_object(class) {
                Ok(id) => id,
                Err(reason) => {
                    self.outcome = MachineOutcome::Failed(reason);
                    return Step::Failed(reason);
                }
            };
            let frame = &mut self.frames[current];
            frame.stack.push(Value::UninitializedObject(id));
            frame.position += 1;
            self.incomplete_clean = was_clean;
            debug_assert!(
                runtime_stack_words(&frame.stack) <= self.program.methods[frame.method].max_stack
            );
            return Step::Advanced { next_pc: self.pc() };
        }

        if let Op::GetStatic(field_id) = instruction.op {
            let field = &self.program.fields[field_id];
            if let Some(text) = http_connection::static_string(field) {
                let value = match http_connection::allocate_http_constant(self, text) {
                    Ok(value) => value,
                    Err(StringFault::Guest(class)) => {
                        return self.throw_implicit_exception(class, instruction.pc, owns_monitor);
                    }
                    Err(StringFault::Host(reason)) => {
                        self.outcome = MachineOutcome::Failed(reason);
                        return Step::Failed(reason);
                    }
                };
                self.frames[current].stack.push(value);
                self.frames[current].position += 1;
                return Step::Advanced { next_pc: self.pc() };
            }
        }

        if self.try_step_hot_op(current, instruction.op) {
            return Step::Advanced { next_pc: self.pc() };
        }
        unreachable!("handled or rejected before execution")
    }

    #[inline]
    pub(super) fn try_step_hot_op(&mut self, current: usize, op: Op) -> bool {
        let instruction = Instruction { pc: 0, op };
        let check_incomplete =
            self.incomplete_clean && self.incomplete_scan_from < self.next_object_id;
        let objects = &self.objects;
        let incomplete_clean = &mut self.incomplete_clean;
        let frame = &mut self.frames[current];
        frame.position += 1;
        match instruction.op {
            Op::ArrayLength | Op::ArrayLoad(_) => {
                if array_access::read(objects, &mut frame.stack, op).is_err() {
                    frame.position -= 1;
                    return false;
                }
            }
            Op::ArrayStore(kind) if kind != ArrayKind::Reference => {
                if array_access::store_primitive(&mut self.objects, &mut frame.stack, kind).is_err()
                {
                    frame.position -= 1;
                    return false;
                }
            }
            Op::Math(call) => {
                let start = frame.stack.len() - call.arity();
                let value = call.evaluate(&frame.stack[start..]);
                frame.stack.truncate(start);
                frame.stack.push(value);
            }
            Op::IntToByte | Op::IntToChar | Op::IntToShort | Op::Negate => {
                let Some(Value::Int(value)) = frame.stack.last_mut() else {
                    unreachable!("verified integer unary operand")
                };
                *value = match instruction.op {
                    Op::IntToByte => i32::from(*value as i8),
                    Op::IntToChar => i32::from(*value as u16),
                    Op::IntToShort => i32::from(*value as i16),
                    Op::Negate => value.wrapping_neg(),
                    _ => unreachable!("integer unary instruction"),
                };
            }
            Op::Nop => {}
            Op::Push(value) => frame.stack.push(Value::Int(value)),
            Op::PushLong(value) => frame.stack.push(Value::Long(value)),
            Op::PushFloat(bits) => frame.stack.push(Value::Float(bits)),
            Op::PushDouble(bits) => frame.stack.push(Value::Double(bits)),
            Op::WideConstant(_) | Op::LoadConstant(_) => {
                unreachable!("constant pool operand was resolved at prepare")
            }
            Op::LoadInt(local) | Op::LoadFloat(local) | Op::LoadReference(local) => frame
                .stack
                .push(frame.locals[local].expect("validated local read")),
            Op::LoadLong(local) | Op::LoadDouble(local) => {
                let value = frame.locals[local].expect("verified wide local");
                debug_assert!(matches!(
                    (instruction.op, value),
                    (Op::LoadLong(_), Value::Long(_)) | (Op::LoadDouble(_), Value::Double(_))
                ));
                debug_assert_eq!(frame.locals[local + 1], None);
                frame.stack.push(value);
            }
            Op::StoreInt(local) | Op::StoreFloat(local) | Op::StoreReference(local) => {
                if check_incomplete
                    && frame.locals[local].is_some_and(|v| is_incomplete_value(objects, v))
                {
                    *incomplete_clean = false;
                }
                let value = frame.stack.pop().expect("validated store");
                store_runtime_local(&mut frame.locals, local, value, 1);
            }
            Op::StoreLong(local) | Op::StoreDouble(local) => {
                if check_incomplete
                    && (frame.locals[local].is_some_and(|v| is_incomplete_value(objects, v))
                        || frame.locals[local + 1].is_some_and(|v| is_incomplete_value(objects, v)))
                {
                    *incomplete_clean = false;
                }
                let value = frame.stack.pop().expect("verified wide store");
                debug_assert!(matches!(
                    (instruction.op, value),
                    (Op::StoreLong(_), Value::Long(_)) | (Op::StoreDouble(_), Value::Double(_))
                ));
                store_runtime_local(&mut frame.locals, local, value, 2);
            }
            Op::PushNull => frame.stack.push(Value::Null),
            Op::Pop
            | Op::Pop2
            | Op::Duplicate
            | Op::Duplicate2
            | Op::DuplicateUnder { .. }
            | Op::Swap => {
                if check_incomplete
                    && ((instruction.op == Op::Pop
                        && frame
                            .stack
                            .last()
                            .is_some_and(|&v| is_incomplete_value(objects, v)))
                        || (instruction.op == Op::Pop2
                            && (frame
                                .stack
                                .last()
                                .is_some_and(|&v| is_incomplete_value(objects, v))
                                || (frame.stack.last().is_some_and(|v| !v.is_wide())
                                    && frame
                                        .stack
                                        .len()
                                        .checked_sub(2)
                                        .and_then(|index| frame.stack.get(index))
                                        .is_some_and(|&v| is_incomplete_value(objects, v))))))
                {
                    *incomplete_clean = false;
                }
                apply_stack_operation(instruction.op, &mut frame.stack, |value| value.is_wide())
                    .expect("verified stack operand layout");
            }
            Op::Increment(local, amount) => {
                let Some(Value::Int(value)) = frame.locals[local] else {
                    unreachable!("validated integer local")
                };
                frame.locals[local] = Some(Value::Int(value.wrapping_add(amount)));
            }
            Op::Add
            | Op::Subtract
            | Op::Multiply
            | Op::Divide
            | Op::Remainder
            | Op::And
            | Op::Or
            | Op::Xor
            | Op::ShiftLeft
            | Op::ShiftRight
            | Op::UnsignedShiftRight => {
                if matches!(instruction.op, Op::Divide | Op::Remainder)
                    && frame.stack.last() == Some(&Value::Int(0))
                {
                    frame.position -= 1;
                    return false;
                }
                let Some(Value::Int(rhs)) = frame.stack.pop() else {
                    unreachable!("validated RHS")
                };
                let Some(Value::Int(lhs)) = frame.stack.pop() else {
                    unreachable!("validated LHS")
                };
                let value = match instruction.op {
                    Op::Add => lhs.wrapping_add(rhs),
                    Op::Subtract => lhs.wrapping_sub(rhs),
                    Op::Multiply => lhs.wrapping_mul(rhs),
                    // Zero was dispatched before mutation; MIN / -1 wraps in Java.
                    Op::Divide => lhs.wrapping_div(rhs),
                    Op::Remainder => lhs.wrapping_rem(rhs),
                    Op::And => lhs & rhs,
                    Op::Or => lhs | rhs,
                    Op::Xor => lhs ^ rhs,
                    // JVM shift distances use the low five bits, including negatives.
                    Op::ShiftLeft => lhs << (rhs as u32 & 31),
                    Op::ShiftRight => lhs >> (rhs as u32 & 31),
                    Op::UnsignedShiftRight => ((lhs as u32) >> (rhs as u32 & 31)) as i32,
                    _ => unreachable!("integer arithmetic instruction"),
                };
                frame.stack.push(Value::Int(value));
            }
            Op::AddFloat
            | Op::SubtractFloat
            | Op::MultiplyFloat
            | Op::DivideFloat
            | Op::RemainderFloat
            | Op::CompareFloat { .. } => {
                let Some(Value::Float(rhs)) = frame.stack.pop() else {
                    unreachable!("verified float RHS")
                };
                let Some(Value::Float(lhs)) = frame.stack.pop() else {
                    unreachable!("verified float LHS")
                };
                let (lhs, rhs) = (f32::from_bits(lhs), f32::from_bits(rhs));
                let value = match instruction.op {
                    Op::AddFloat => float_result(lhs + rhs),
                    Op::SubtractFloat => float_result(lhs - rhs),
                    Op::MultiplyFloat => float_result(lhs * rhs),
                    Op::DivideFloat => float_result(lhs / rhs),
                    Op::RemainderFloat => float_result(lhs % rhs),
                    Op::CompareFloat { nan_result } => compare_floating(lhs, rhs, nan_result),
                    _ => unreachable!("binary float instruction"),
                };
                frame.stack.push(value);
            }
            Op::NegateFloat
            | Op::IntToFloat
            | Op::LongToFloat
            | Op::FloatToInt
            | Op::FloatToLong
            | Op::NegateDouble
            | Op::IntToDouble
            | Op::LongToDouble
            | Op::FloatToDouble
            | Op::DoubleToInt
            | Op::DoubleToLong
            | Op::DoubleToFloat => {
                let input = frame.stack.last_mut().expect("verified conversion operand");
                *input = match (instruction.op, *input) {
                    (Op::NegateFloat, Value::Float(bits)) => Value::Float(bits ^ 0x8000_0000),
                    (Op::IntToFloat, Value::Int(value)) => Value::Float((value as f32).to_bits()),
                    (Op::LongToFloat, Value::Long(value)) => Value::Float((value as f32).to_bits()),
                    // Rust's saturating, toward-zero casts implement the JVM rules,
                    // including NaN to zero and infinities to the integer endpoints.
                    (Op::FloatToInt, Value::Float(bits)) => Value::Int(f32::from_bits(bits) as i32),
                    (Op::FloatToLong, Value::Float(bits)) => {
                        Value::Long(f32::from_bits(bits) as i64)
                    }
                    (Op::NegateDouble, Value::Double(bits)) => Value::Double(bits ^ (1 << 63)),
                    (Op::IntToDouble, Value::Int(value)) => {
                        Value::Double(f64::from(value).to_bits())
                    }
                    (Op::LongToDouble, Value::Long(value)) => {
                        Value::Double((value as f64).to_bits())
                    }
                    (Op::FloatToDouble, Value::Float(bits)) => {
                        double_result(f64::from(f32::from_bits(bits)))
                    }
                    (Op::DoubleToInt, Value::Double(bits)) => {
                        Value::Int(f64::from_bits(bits) as i32)
                    }
                    (Op::DoubleToLong, Value::Double(bits)) => {
                        Value::Long(f64::from_bits(bits) as i64)
                    }
                    (Op::DoubleToFloat, Value::Double(bits)) => {
                        float_result(f64::from_bits(bits) as f32)
                    }
                    _ => unreachable!("verified floating-point unary instruction"),
                };
            }
            Op::AddDouble
            | Op::SubtractDouble
            | Op::MultiplyDouble
            | Op::DivideDouble
            | Op::RemainderDouble
            | Op::CompareDouble { .. } => {
                let Some(Value::Double(rhs)) = frame.stack.pop() else {
                    unreachable!("verified double RHS")
                };
                let Some(Value::Double(lhs)) = frame.stack.pop() else {
                    unreachable!("verified double LHS")
                };
                let lhs = f64::from_bits(lhs);
                let rhs = f64::from_bits(rhs);
                frame.stack.push(match instruction.op {
                    Op::AddDouble => double_result(lhs + rhs),
                    Op::SubtractDouble => double_result(lhs - rhs),
                    Op::MultiplyDouble => double_result(lhs * rhs),
                    Op::DivideDouble => double_result(lhs / rhs),
                    Op::RemainderDouble => double_result(lhs % rhs),
                    Op::CompareDouble { nan_result } => compare_floating(lhs, rhs, nan_result),
                    _ => unreachable!("verified double binary instruction"),
                });
            }
            Op::AddLong
            | Op::SubtractLong
            | Op::MultiplyLong
            | Op::DivideLong
            | Op::RemainderLong
            | Op::AndLong
            | Op::OrLong
            | Op::XorLong => {
                if matches!(instruction.op, Op::DivideLong | Op::RemainderLong)
                    && frame.stack.last() == Some(&Value::Long(0))
                {
                    frame.position -= 1;
                    return false;
                }
                let Some(Value::Long(rhs)) = frame.stack.pop() else {
                    unreachable!("validated long RHS")
                };
                let Some(Value::Long(lhs)) = frame.stack.pop() else {
                    unreachable!("validated long LHS")
                };
                let value = match instruction.op {
                    Op::AddLong => lhs.wrapping_add(rhs),
                    Op::SubtractLong => lhs.wrapping_sub(rhs),
                    Op::MultiplyLong => lhs.wrapping_mul(rhs),
                    Op::DivideLong => lhs.wrapping_div(rhs),
                    Op::RemainderLong => lhs.wrapping_rem(rhs),
                    Op::AndLong => lhs & rhs,
                    Op::OrLong => lhs | rhs,
                    Op::XorLong => lhs ^ rhs,
                    _ => unreachable!("long arithmetic instruction"),
                };
                frame.stack.push(Value::Long(value));
            }
            Op::ShiftLeftLong | Op::ShiftRightLong | Op::UnsignedShiftRightLong => {
                let Some(Value::Int(distance)) = frame.stack.pop() else {
                    unreachable!("validated long shift distance")
                };
                let Some(Value::Long(value)) = frame.stack.pop() else {
                    unreachable!("validated long shift value")
                };
                let distance = distance as u32 & 63;
                let result = match instruction.op {
                    Op::ShiftLeftLong => value << distance,
                    Op::ShiftRightLong => value >> distance,
                    Op::UnsignedShiftRightLong => ((value as u64) >> distance) as i64,
                    _ => unreachable!("long shift instruction"),
                };
                frame.stack.push(Value::Long(result));
            }
            Op::NegateLong => {
                let Some(Value::Long(value)) = frame.stack.pop() else {
                    unreachable!("validated long negation")
                };
                frame.stack.push(Value::Long(value.wrapping_neg()));
            }
            Op::IntToLong => {
                let Some(Value::Int(value)) = frame.stack.pop() else {
                    unreachable!("validated i2l")
                };
                frame.stack.push(Value::Long(i64::from(value)));
            }
            Op::LongToInt => {
                let Some(Value::Long(value)) = frame.stack.pop() else {
                    unreachable!("validated l2i")
                };
                frame.stack.push(Value::Int(value as i32));
            }
            Op::CompareLong => {
                let Some(Value::Long(rhs)) = frame.stack.pop() else {
                    unreachable!("validated lcmp RHS")
                };
                let Some(Value::Long(lhs)) = frame.stack.pop() else {
                    unreachable!("validated lcmp LHS")
                };
                frame.stack.push(Value::Int(match lhs.cmp(&rhs) {
                    std::cmp::Ordering::Less => -1,
                    std::cmp::Ordering::Equal => 0,
                    std::cmp::Ordering::Greater => 1,
                }));
            }
            Op::ZeroBranch(condition, target) => {
                let Some(Value::Int(value)) = frame.stack.pop() else {
                    unreachable!("validated unary integer branch")
                };
                if condition.test(value, 0) {
                    frame.position = target;
                }
            }
            Op::CompareBranch(condition, target) => {
                let Some(Value::Int(rhs)) = frame.stack.pop() else {
                    unreachable!("validated RHS")
                };
                let Some(Value::Int(lhs)) = frame.stack.pop() else {
                    unreachable!("validated LHS")
                };
                if condition.test(lhs, rhs) {
                    frame.position = target;
                }
            }
            Op::ReferenceCompareBranch(condition, target) => {
                let rhs = frame.stack.pop().expect("validated reference RHS");
                let lhs = frame.stack.pop().expect("validated reference LHS");
                let same_reference = reference_identity(lhs) == reference_identity(rhs);
                let take_branch = match condition {
                    Comparison::Equal => same_reference,
                    Comparison::NotEqual => !same_reference,
                    _ => unreachable!("only reference equality branches are decoded"),
                };
                if take_branch {
                    frame.position = target;
                }
            }
            Op::NullBranch(branch_if_null, target) => {
                let value = frame.stack.pop().expect("validated reference");
                if matches!(value, Value::Null) == branch_if_null {
                    frame.position = target;
                }
            }
            Op::GetStatic(field_id) => {
                let field = &self.program.fields[field_id];
                if http_connection::static_string(field).is_some() {
                    frame.position -= 1;
                    return false;
                }
                frame.stack.push(self.static_fields[field.slot]);
            }
            Op::PutStatic(field_id) => {
                let field = &self.program.fields[field_id];
                let value = *frame.stack.last().expect("verified field value");
                if !runtime_value_assignable(
                    value,
                    field.value_type,
                    &self.program.class_environment,
                    objects,
                ) {
                    frame.position -= 1;
                    return false;
                }
                let value = frame.stack.pop().expect("verified field value");
                if check_incomplete && is_incomplete_value(objects, self.static_fields[field.slot])
                {
                    *incomplete_clean = false;
                }
                self.static_fields[field.slot] = field.normalize_store_value(value);
            }
            Op::Goto(target) => frame.position = target,
            Op::Switch(id) => {
                let Some(Value::Int(key)) = frame.stack.pop() else {
                    unreachable!("verified switch key")
                };
                frame.position = self.program.methods[frame.method].switches[id].destination(key);
            }
            _ => {
                frame.position -= 1;
                return false;
            }
        }
        debug_assert!(
            runtime_stack_words(&frame.stack) <= self.program.methods[frame.method].max_stack
        );
        true
    }

    /// Guest instruction budget spans every nested call. Failure is terminal
    /// and separately inspectable; budget exhaustion leaves frames resumable.
    pub fn run(&mut self, budget: usize) -> Option<i32> {
        match self.outcome {
            MachineOutcome::Returned(value) => return Some(value),
            MachineOutcome::Running => {}
            MachineOutcome::Failed(_)
            | MachineOutcome::Uncaught(_)
            | MachineOutcome::HostTerminated(_) => return None,
            MachineOutcome::AwaitingHost => return None,
        }
        for _ in 0..budget.min(MAX_RUN_STEPS) {
            match self.step() {
                Step::Returned(value) | Step::AlreadyReturned(value) => return Some(value),
                Step::HostRequested(_)
                | Step::AwaitingHost
                | Step::HostPrecondition(_)
                | Step::HostTerminated(_)
                | Step::AlreadyHostTerminated(_) => return None,
                Step::Failed(_)
                | Step::AlreadyFailed(_)
                | Step::Uncaught(_)
                | Step::MonitorBlocked(_)
                | Step::ClassInitializationBlocked(_)
                | Step::TimerBlocked { .. }
                | Step::AlreadyUncaught(_) => return None,
                Step::Advanced { .. } | Step::GarbageCollected { .. } => {}
            }
        }
        None
    }

    pub(super) fn begin_host_call(
        &mut self,
        frame_index: usize,
        method_id: usize,
        operation: HostOperation,
        call_site_pc: usize,
    ) -> Step {
        let method = &self.program.methods[method_id];
        debug_assert_eq!(method.native_hook, Some(operation));
        debug_assert_eq!(method.parameters, [ValueType::Int]);
        debug_assert_eq!(method.return_type, ReturnType::Int);
        self.register_host_call(frame_index, operation, call_site_pc)
    }

    pub(super) fn register_host_call(
        &mut self,
        frame_index: usize,
        operation: HostOperation,
        call_site_pc: usize,
    ) -> Step {
        match self.host_binding {
            HostBindingState::Unbound => {
                return Step::HostPrecondition(HostPreconditionFailure::ActivationRequired);
            }
            HostBindingState::Retired => {
                return Step::HostPrecondition(HostPreconditionFailure::ActivationRetired);
            }
            HostBindingState::Bound { .. } => {}
        }
        if self.next_request_sequence == u64::MAX {
            return Step::HostPrecondition(HostPreconditionFailure::RequestSequenceExhausted);
        }

        let frame = &self.frames[frame_index];
        let Some(Value::Int(argument)) = frame.stack.last().copied() else {
            unreachable!("verified native argument")
        };
        let continuation = self.program.methods[frame.method]
            .instructions
            .get(frame.position + 1)
            .expect("validated native call has a continuation")
            .pc;
        let pending = PendingHostCall {
            operation,
            argument,
            sequence: self.next_request_sequence,
            caller_method: frame.method,
            call_site_pc,
            continuation_pc: continuation,
        };

        let frame = &mut self.frames[frame_index];
        frame.stack.pop();
        frame.position += 1;
        self.next_request_sequence += 1;
        self.pending_host_call = Some(pending);
        self.outcome = MachineOutcome::AwaitingHost;
        Step::HostRequested(
            self.pending_host_request()
                .expect("preflight established live host binding"),
        )
    }
}

pub(super) fn compare_floating<T: PartialOrd>(left: T, right: T, nan_result: i32) -> Value {
    use std::cmp::Ordering;
    Value::Int(match left.partial_cmp(&right) {
        Some(Ordering::Less) => -1,
        Some(Ordering::Equal) => 0,
        Some(Ordering::Greater) => 1,
        None => nan_result,
    })
}

pub(super) fn double_result(value: f64) -> Value {
    let bits = if value.is_nan() {
        0x7ff8_0000_0000_0000
    } else {
        value.to_bits()
    };
    Value::Double(bits)
}

pub(super) fn float_result(value: f32) -> Value {
    // Keep arithmetic-produced NaNs deterministic across host processors.
    let bits = if value.is_nan() {
        0x7fc0_0000
    } else {
        value.to_bits()
    };
    Value::Float(bits)
}

pub(super) fn push_host_result(
    frame: Option<&mut IntFrame>,
    program: &IntProgram,
    pending: PendingHostCall,
    result: i32,
) -> Result<(), HostEventError> {
    if pending.operation == HostOperation::Echo && result != pending.argument {
        return Err(HostEventError::MismatchedEchoResult);
    }
    let frame = frame.ok_or(HostEventError::NoPendingRequest)?;
    if frame.method != pending.caller_method
        || runtime_stack_words(&frame.stack) >= program.methods[frame.method].max_stack
    {
        return Err(HostEventError::NoPendingRequest);
    }
    frame
        .stack
        .try_reserve(1)
        .map_err(|_| HostEventError::AllocationFailed)?;
    frame.stack.push(Value::Int(result));
    Ok(())
}

#[inline]
fn is_incomplete_value(objects: &[ObjectRecord], value: Value) -> bool {
    match value {
        Value::UninitializedObject(_) => true,
        Value::Object(id) => {
            heap_object(objects, id).is_some_and(|object| !object.construction_complete)
        }
        _ => false,
    }
}
