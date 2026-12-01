// SPDX-License-Identifier: GPL-3.0-only
//! MIDP Choice selection semantics shared by ChoiceGroup and List.

use super::{form::ItemState, form_binding::Call, *};

pub(super) const MAX_ELEMENTS: usize = 1024;
const INVALID: LcduiFault = LcduiFault::Guest(ClassId::IllegalArgumentException);
const NULL: LcduiFault = LcduiFault::Guest(ClassId::NullPointerException);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[repr(i32)]
pub enum ChoiceGroupKind {
    #[default]
    Exclusive = 1,
    Multiple = 2,
    Popup = 4,
}

impl ChoiceGroupKind {
    pub(super) fn from_int(value: i32) -> Option<Self> {
        match value {
            1 => Some(Self::Exclusive),
            2 => Some(Self::Multiple),
            4 => Some(Self::Popup),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(super) struct ChoiceGroupState {
    pub item: ItemState,
    pub choices: State,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(super) struct State {
    pub kind: ChoiceGroupKind,
    pub fit: i32,
    pub elements: Vec<ChoiceElement>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct ChoiceElement {
    pub text: ObjectId,
    pub source: Option<ObjectId>,
    pub snapshot: Option<ObjectId>,
    pub selected: bool,
}

impl ChoiceElement {
    fn new(text: ObjectId, source: Option<ObjectId>) -> Self {
        Self {
            text,
            source,
            snapshot: None,
            selected: false,
        }
    }

    pub(super) fn display_image(self, objects: &[ObjectRecord]) -> Option<&RasterImage> {
        image(objects, self.snapshot.or(self.source)?)
    }
}

impl State {
    fn ensure_selection(&mut self) {
        if self.kind == ChoiceGroupKind::Multiple
            || self.elements.iter().any(|element| element.selected)
        {
            return;
        }
        if let Some(first) = self.elements.first_mut() {
            first.selected = true;
        }
    }

    pub(super) fn selected_index(&self) -> Option<usize> {
        if self.kind == ChoiceGroupKind::Multiple {
            return None;
        }
        self.elements.iter().position(|element| element.selected)
    }

    pub(super) fn changes_selection(&self, index: usize, selected: bool) -> Option<bool> {
        let element = self.elements.get(index)?;
        Some((self.kind == ChoiceGroupKind::Multiple || selected) && element.selected != selected)
    }

    pub(super) fn set_selection(&mut self, index: usize, selected: bool) {
        if self.kind == ChoiceGroupKind::Multiple {
            self.elements[index].selected = selected;
        } else if selected {
            for (position, element) in self.elements.iter_mut().enumerate() {
                element.selected = position == index;
            }
        }
    }
}

pub(super) fn group(objects: &[ObjectRecord], id: ObjectId) -> Option<&ChoiceGroupState> {
    match &heap_object(objects, id)?.body {
        ObjectBody::ChoiceGroup(group) => Some(group),
        _ => None,
    }
}

pub(super) fn get(objects: &[ObjectRecord], id: ObjectId) -> Option<&State> {
    match &heap_object(objects, id)?.body {
        ObjectBody::ChoiceGroup(group) => Some(&group.choices),
        ObjectBody::List(list) => Some(&list.choices),
        _ => None,
    }
}

fn get_mut(objects: &mut [ObjectRecord], id: ObjectId) -> &mut State {
    state_mut(&mut heap_object_mut(objects, id).expect("live Choice").body)
}

fn state_mut(body: &mut ObjectBody) -> &mut State {
    match body {
        ObjectBody::ChoiceGroup(group) => &mut group.choices,
        ObjectBody::List(list) => &mut list.choices,
        _ => unreachable!("verified Choice"),
    }
}

fn image(objects: &[ObjectRecord], id: ObjectId) -> Option<&RasterImage> {
    match heap_object(objects, id)? {
        ObjectRecord {
            body: ObjectBody::Image(image),
            construction_complete: true,
            ..
        } => Some(image),
        _ => None,
    }
}

fn reference_array(objects: &[ObjectRecord], id: ObjectId) -> &[ObjectId] {
    match &heap_object(objects, id).expect("live typed array").body {
        ObjectBody::ReferenceArray(values) => values,
        _ => unreachable!("verified reference array"),
    }
}

fn mutable_images<'a>(
    objects: &'a [ObjectRecord],
    ids: impl Iterator<Item = ObjectId> + 'a,
) -> impl Iterator<Item = &'a RasterImage> {
    ids.filter_map(|id| image(objects, id).filter(|image| image.is_mutable()))
}

fn snapshot_size<'a>(images: impl Iterator<Item = &'a RasterImage>) -> (usize, usize) {
    images.fold((0, 0), |(count, bytes), image| {
        let pixels = image.surface().pixels().len();
        (count + 1, bytes.saturating_add(pixels * 4))
    })
}

pub(super) fn allocation_need(
    call: Call,
    frame: &IntFrame,
    objects: &[ObjectRecord],
) -> gc::AllocationNeed {
    let Some(Value::Object(id)) = frame.stack.last() else {
        return gc::AllocationNeed::Object;
    };
    let (objects, bytes) = match call {
        Call::ChoiceGroupInitElements | Call::ListInitElements => {
            let ids = reference_array(objects, *id);
            if ids.len() > MAX_ELEMENTS {
                return gc::AllocationNeed::Object;
            }
            snapshot_size(mutable_images(objects, ids.iter().copied()))
        }
        Call::ChoiceAppend | Call::ChoiceInsert | Call::ChoiceSet => {
            snapshot_size(mutable_images(objects, std::iter::once(*id)))
        }
        _ => return gc::AllocationNeed::Object,
    };
    gc::AllocationNeed::ImageBatch { objects, bytes }
}

impl IntMachine {
    pub(super) fn call_choice(
        &mut self,
        call: Call,
        receiver: ObjectId,
        args: &[Value],
    ) -> Result<Option<Value>, LcduiFault> {
        use form::{int, nullable_object};
        let group = get(&self.objects, receiver).expect("live Choice");
        let count = group.elements.len();
        match call {
            Call::ChoiceGroupInit | Call::ChoiceGroupInitElements => {
                let kind = ChoiceGroupKind::from_int(int(args[2])).ok_or(INVALID)?;
                let arrays = (call == Call::ChoiceGroupInitElements).then(|| (args[3], args[4]));
                let choices = self.prepare_choices(kind, arrays)?;
                let object =
                    heap_object_mut(&mut self.objects, receiver).expect("allocated ChoiceGroup");
                let ObjectBody::ChoiceGroup(group) = &mut object.body else {
                    unreachable!("verified ChoiceGroup constructor");
                };
                group.item.label = nullable_object(args[1]);
                group.choices = choices;
                Ok(None)
            }
            Call::ChoiceSize => Ok(Some(Value::Int(count as i32))),
            Call::ChoiceGetFitPolicy => Ok(Some(Value::Int(group.fit))),
            Call::ChoiceGetSelectedIndex => Ok(Some(Value::Int(
                group.selected_index().map_or(-1, |index| index as i32),
            ))),
            Call::ChoiceGetString | Call::ChoiceGetImage | Call::ChoiceIsSelected => {
                let entry = group.elements[form::index(args[1], count, false)?];
                let value = match call {
                    Call::ChoiceGetString => Value::Object(entry.text),
                    Call::ChoiceGetImage => entry.source.map_or(Value::Null, Value::Object),
                    _ => Value::Int(i32::from(entry.selected)),
                };
                Ok(Some(value))
            }
            Call::ChoiceAppend | Call::ChoiceInsert | Call::ChoiceSet => {
                let append = call == Call::ChoiceAppend;
                let replace = call == Call::ChoiceSet;
                let (index, text, image) = if append {
                    (count, args[1], args[2])
                } else {
                    (form::index(args[1], count, !replace)?, args[2], args[3])
                };
                let mut element =
                    ChoiceElement::new(nullable_object(text).ok_or(NULL)?, nullable_object(image));
                if replace {
                    element.selected = group.elements[index].selected;
                } else {
                    let elements = &mut get_mut(&mut self.objects, receiver).elements;
                    if elements.len() >= MAX_ELEMENTS {
                        return Err(ExecutionError::ArrayLimitExceeded.into());
                    }
                    elements
                        .try_reserve(1)
                        .map_err(|_| ExecutionError::AllocationFailed)?;
                }
                self.capture_choice_images(std::slice::from_mut(&mut element))?;
                let group = get_mut(&mut self.objects, receiver);
                if replace {
                    group.elements[index] = element;
                } else {
                    group.elements.insert(index, element);
                    group.ensure_selection();
                }
                self.invalidate_choice(receiver);
                Ok(append.then_some(Value::Int(index as i32)))
            }
            Call::ChoiceDelete | Call::ChoiceDeleteAll => {
                let index = if call == Call::ChoiceDelete {
                    Some(form::index(args[1], count, false)?)
                } else {
                    None
                };
                let group = get_mut(&mut self.objects, receiver);
                if let Some(index) = index {
                    group.elements.remove(index);
                    group.ensure_selection();
                } else {
                    group.elements.clear();
                }
                self.invalidate_choice(receiver);
                Ok(None)
            }
            Call::ChoiceSetFitPolicy => {
                let fit = int(args[1]);
                if !(0..=2).contains(&fit) {
                    return Err(INVALID);
                }
                get_mut(&mut self.objects, receiver).fit = fit;
                self.invalidate_choice(receiver);
                Ok(None)
            }
            Call::ChoiceSetSelectedIndex => {
                let index = form::index(args[1], count, false)?;
                self.update_choice_selection(receiver, index, int(args[2]) & 1 != 0);
                Ok(None)
            }
            Call::ChoiceGetSelectedFlags | Call::ChoiceSetSelectedFlags => {
                let flags = nullable_object(args[1]).ok_or(NULL)?;
                self.choice_flags(receiver, flags, call, count)
            }
            Call::ChoiceSetFont => {
                let _ = form::index(args[1], count, false)?;
                self.invalidate_choice(receiver);
                Ok(None)
            }
            Call::ChoiceGetFont => {
                let _ = form::index(args[1], count, false)?;
                Ok(Some(Value::Null))
            }
            _ => unreachable!("ChoiceGroup call"),
        }
    }

    pub(super) fn prepare_choices(
        &mut self,
        kind: ChoiceGroupKind,
        arrays: Option<(Value, Value)>,
    ) -> Result<State, LcduiFault> {
        let mut elements = match arrays {
            Some((text, images)) => self.choice_elements_from_arrays(text, images)?,
            None => Vec::new(),
        };
        self.capture_choice_images(&mut elements)?;
        let mut choices = State {
            kind,
            fit: 0,
            elements,
        };
        choices.ensure_selection();
        Ok(choices)
    }

    fn choice_elements_from_arrays(
        &self,
        text: Value,
        images: Value,
    ) -> Result<Vec<ChoiceElement>, LcduiFault> {
        let text = reference_array(&self.objects, form::nullable_object(text).ok_or(NULL)?);
        let images = form::nullable_object(images).map(|id| reference_array(&self.objects, id));
        if images.is_some_and(|images| images.len() != text.len()) {
            return Err(INVALID);
        }
        if text.contains(&ObjectId(0)) {
            return Err(NULL);
        }
        if text.len() > MAX_ELEMENTS {
            return Err(ExecutionError::ArrayLimitExceeded.into());
        }
        let mut elements = Vec::new();
        elements
            .try_reserve_exact(text.len())
            .map_err(|_| ExecutionError::AllocationFailed)?;
        for (i, &label) in text.iter().enumerate() {
            let image = images.map(|images| images[i]).filter(|id| id.0 != 0);
            elements.push(ChoiceElement::new(label, image));
        }
        Ok(elements)
    }

    fn capture_choice_images(&mut self, elements: &mut [ChoiceElement]) -> Result<(), LcduiFault> {
        let (count, bytes) = snapshot_size(mutable_images(
            &self.objects,
            elements.iter().filter_map(|element| element.source),
        ));
        if count == 0 {
            return Ok(());
        }
        if self.objects.len() + count > self.heap_limits.object_records {
            return Err(ExecutionError::ObjectLimitExceeded.into());
        }
        if gc::under_pressure(
            self,
            gc::AllocationNeed::ImageBatch {
                objects: count,
                bytes,
            },
        ) {
            return Err(ExecutionError::ImageLimitExceeded.into());
        }
        self.next_object_id
            .checked_add(count as u64)
            .ok_or(ExecutionError::ObjectIdExhausted)?;
        self.objects
            .try_reserve_exact(count)
            .map_err(|_| ExecutionError::AllocationFailed)?;

        let mut snapshots = Vec::new();
        snapshots
            .try_reserve_exact(count)
            .map_err(|_| ExecutionError::AllocationFailed)?;
        for (index, element) in elements.iter().enumerate() {
            if let Some(image) = element
                .source
                .and_then(|id| image(&self.objects, id))
                .filter(|image| image.is_mutable())
            {
                snapshots.push((
                    index,
                    image
                        .immutable_copy()
                        .map_err(|_| ExecutionError::AllocationFailed)?,
                ));
            }
        }

        for (index, snapshot) in snapshots {
            let id = self.available_object_id().expect("reserved image ID");
            self.push_non_user_object(ObjectRecord {
                id,
                class: ClassId::Image,
                construction_complete: true,
                throwable_trace: None,
                body: ObjectBody::Image(snapshot),
            });
            elements[index].snapshot = Some(id);
        }
        Ok(())
    }

    fn choice_flags(
        &mut self,
        receiver: ObjectId,
        array: ObjectId,
        call: Call,
        count: usize,
    ) -> Result<Option<Value>, LcduiFault> {
        let choice_index = object_index(&self.objects, receiver).expect("live ChoiceGroup");
        let array_index = object_index(&self.objects, array).expect("live flags");
        let (choice, array) = distinct_objects_mut(&mut self.objects, choice_index, array_index);
        let ObjectBody::BooleanArray(flags) = &mut array.body else {
            unreachable!("verified Choice flags");
        };
        let group = state_mut(&mut choice.body);
        if flags.len() < count {
            return Err(INVALID);
        }
        if call == Call::ChoiceGetSelectedFlags {
            flags.fill(false);
            let mut selected = 0;
            for (flag, element) in flags.iter_mut().zip(&group.elements) {
                *flag = element.selected;
                selected += i32::from(*flag);
            }
            return Ok(Some(Value::Int(selected)));
        }
        if group.kind == ChoiceGroupKind::Multiple {
            for (element, &selected) in group.elements.iter_mut().zip(&**flags) {
                element.selected = selected;
            }
        } else if count > 0 {
            let index = flags[..count]
                .iter()
                .position(|&selected| selected)
                .unwrap_or(0);
            group.set_selection(index, true);
        }
        self.invalidate_choice(receiver);
        Ok(None)
    }

    pub(super) fn update_choice_selection(&mut self, id: ObjectId, index: usize, selected: bool) {
        get_mut(&mut self.objects, id).set_selection(index, selected);
        self.invalidate_choice(id);
    }

    fn invalidate_choice(&mut self, id: ObjectId) {
        if let Some(list) = list::get_mut(&mut self.objects, id) {
            list.choices_changed();
        } else if let Some(owner) = group(&self.objects, id)
            .expect("live ChoiceGroup")
            .item
            .owner
        {
            form::get_mut(&mut self.objects, owner)
                .expect("live Form")
                .dirty = true;
        }
    }
}

#[cfg(feature = "legacy-checkpoint")]
pub(super) fn encode(
    writer: &mut CheckpointWriter,
    group: &ChoiceGroupState,
) -> Result<(), CheckpointError> {
    writer.object_id(group.item.label.unwrap_or(ObjectId(0)))?;
    writer.object_id(group.item.owner.unwrap_or(ObjectId(0)))?;
    encode_choices(writer, &group.choices)?;
    encode_instance_fields(writer, &group.item.fields)
}

#[cfg(feature = "legacy-checkpoint")]
pub(super) fn encode_choices(
    writer: &mut CheckpointWriter,
    choices: &State,
) -> Result<(), CheckpointError> {
    writer.i32(choices.kind as i32)?;
    writer.i32(choices.fit)?;
    writer.u16(choices.elements.len())?;
    for element in &choices.elements {
        writer.object_id(element.text)?;
        writer.object_id(element.source.unwrap_or(ObjectId(0)))?;
        writer.object_id(element.snapshot.unwrap_or(ObjectId(0)))?;
        writer.u8(u8::from(element.selected))?;
    }
    Ok(())
}

#[cfg(feature = "legacy-checkpoint")]
pub(super) fn decode(
    reader: &mut CheckpointReader<'_>,
    field_limit: usize,
) -> Result<ObjectBody, CheckpointError> {
    let label = optional(reader.object_id()?);
    let owner = optional(reader.object_id()?);
    let choices = decode_choices(reader)?;
    Ok(ObjectBody::ChoiceGroup(ChoiceGroupState {
        item: ItemState {
            fields: decode_field_values(reader, field_limit)?,
            label,
            text: None,
            owner,
            layout: 0,
            appearance_mode: 0,
        },
        choices,
    }))
}

#[cfg(feature = "legacy-checkpoint")]
fn optional(id: ObjectId) -> Option<ObjectId> {
    (id.0 != 0).then_some(id)
}

#[cfg(feature = "legacy-checkpoint")]
pub(super) fn decode_choices(reader: &mut CheckpointReader<'_>) -> Result<State, CheckpointError> {
    let kind = ChoiceGroupKind::from_int(reader.i32()?).ok_or(CheckpointError::InvalidEncoding)?;
    let fit = reader.i32()?;
    let count = bounded_count(reader.u16()?, MAX_ELEMENTS)?;
    let mut elements = Vec::new();
    elements
        .try_reserve_exact(count)
        .map_err(|_| CheckpointError::AllocationFailed)?;
    for _ in 0..count {
        elements.push(ChoiceElement {
            text: reader.object_id()?,
            source: optional(reader.object_id()?),
            snapshot: optional(reader.object_id()?),
            selected: match reader.u8()? {
                0 => false,
                1 => true,
                _ => return Err(CheckpointError::InvalidEncoding),
            },
        });
    }
    Ok(State {
        kind,
        fit,
        elements,
    })
}

pub(super) fn valid(group: &State, objects: &[ObjectRecord]) -> bool {
    (0..=2).contains(&group.fit)
        && group.elements.len() <= MAX_ELEMENTS
        && (group.kind == ChoiceGroupKind::Multiple
            || group
                .elements
                .iter()
                .filter(|element| element.selected)
                .count()
                == usize::from(!group.elements.is_empty()))
        && group.elements.iter().all(|element| {
            heap_object(objects, element.text).is_some_and(|record| {
                record.class == ClassId::String && record.construction_complete
            }) && match (element.source, element.snapshot) {
                (None, None) => true,
                (Some(source), None) => {
                    image(objects, source).is_some_and(|image| !image.is_mutable())
                }
                (Some(source), Some(snapshot)) => image(objects, source)
                    .zip(image(objects, snapshot))
                    .is_some_and(|(source, snapshot)| {
                        source.is_mutable()
                            && !snapshot.is_mutable()
                            && source.surface().dimensions() == snapshot.surface().dimensions()
                    }),
                (None, Some(_)) => false,
            }
        })
}
