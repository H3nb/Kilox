// SPDX-License-Identifier: GPL-3.0-only
//! MIDP Form and item declarations and their prepared synthetic frames.

use super::*;

const SCREEN_NAME: &[u8] = b"javax/microedition/lcdui/Screen";
const FORM_NAME: &[u8] = b"javax/microedition/lcdui/Form";
const ITEM_NAME: &[u8] = b"javax/microedition/lcdui/Item";
const STRING_ITEM_NAME: &[u8] = b"javax/microedition/lcdui/StringItem";
const TEXT_FIELD_NAME: &[u8] = b"javax/microedition/lcdui/TextField";
const ITEM_STATE_LISTENER_NAME: &[u8] = b"javax/microedition/lcdui/ItemStateListener";
const CHOICE_GROUP_NAME: &[u8] = b"javax/microedition/lcdui/ChoiceGroup";
const CHOICE_NAME: &[u8] = b"javax/microedition/lcdui/Choice";
const ALERT_NAME: &[u8] = b"javax/microedition/lcdui/Alert";
const ALERT_TYPE_NAME: &[u8] = b"javax/microedition/lcdui/AlertType";

const FORM_INIT: (&[u8], &[u8]) = (b"<init>", b"(Ljava/lang/String;)V");
const STRING_ITEM_INIT: (&[u8], &[u8]) = (b"<init>", b"(Ljava/lang/String;Ljava/lang/String;)V");
const STRING_ITEM_INIT_APPEARANCE: (&[u8], &[u8]) =
    (b"<init>", b"(Ljava/lang/String;Ljava/lang/String;I)V");
const TEXT_FIELD_INIT: (&[u8], &[u8]) = (b"<init>", b"(Ljava/lang/String;Ljava/lang/String;II)V");
pub(super) const ITEM_STATE_CHANGED: (&[u8], &[u8]) =
    (b"itemStateChanged", b"(Ljavax/microedition/lcdui/Item;)V");
const CHOICE_METHODS: &[(&[u8], &[u8])] = &[
    (b"size", b"()I"),
    (
        b"append",
        b"(Ljava/lang/String;Ljavax/microedition/lcdui/Image;)I",
    ),
    (
        b"insert",
        b"(ILjava/lang/String;Ljavax/microedition/lcdui/Image;)V",
    ),
    (
        b"set",
        b"(ILjava/lang/String;Ljavax/microedition/lcdui/Image;)V",
    ),
    (b"delete", b"(I)V"),
    (b"deleteAll", b"()V"),
    (b"getString", b"(I)Ljava/lang/String;"),
    (b"getImage", b"(I)Ljavax/microedition/lcdui/Image;"),
    (b"isSelected", b"(I)Z"),
    (b"getSelectedIndex", b"()I"),
    (b"setSelectedIndex", b"(IZ)V"),
    (b"getSelectedFlags", b"([Z)I"),
    (b"setSelectedFlags", b"([Z)V"),
    (b"getFitPolicy", b"()I"),
    (b"setFitPolicy", b"(I)V"),
];

const CALLS: &[Call] = &[
    Call::FormInit,
    Call::FormInitItems,
    Call::StringItemInit,
    Call::StringItemInitAppearance,
    Call::StringItemGetAppearanceMode,
    Call::AppendItem,
    Call::AppendString,
    Call::AppendImage,
    Call::Insert,
    Call::Set,
    Call::Size,
    Call::Get,
    Call::Delete,
    Call::DeleteAll,
    Call::GetLabel,
    Call::SetLabel,
    Call::ItemGetLayout,
    Call::ItemSetLayout,
    Call::ItemSetPreferredSize,
    Call::ItemGetPreferredWidth,
    Call::ItemGetPreferredHeight,
    Call::ItemGetMinimumWidth,
    Call::ItemGetMinimumHeight,
    Call::GetText,
    Call::SetText,
    Call::StringItemSetFont,
    Call::StringItemGetFont,
    Call::ItemAddCommand,
    Call::ItemRemoveCommand,
    Call::ItemSetDefaultCommand,
    Call::SetItemCommandListener,
    Call::TextFieldInit,
    Call::GetString,
    Call::SetString,
    Call::GetMaxSize,
    Call::SetMaxSize,
    Call::TextSize,
    Call::GetCaretPosition,
    Call::GetChars,
    Call::SetChars,
    Call::GetConstraints,
    Call::SetConstraints,
    Call::TextFieldDelete,
    Call::TextFieldInsertString,
    Call::TextFieldInsertChars,
    Call::SetItemStateListener,
    Call::ListInit,
    Call::ListInitElements,
    Call::ListSetTitle,
    Call::ListSetSelectCommand,
    Call::ChoiceGroupInit,
    Call::ChoiceGroupInitElements,
    Call::ChoiceAppend,
    Call::ChoiceInsert,
    Call::ChoiceSet,
    Call::ChoiceDelete,
    Call::ChoiceDeleteAll,
    Call::ChoiceSize,
    Call::ChoiceGetString,
    Call::ChoiceGetImage,
    Call::ChoiceIsSelected,
    Call::ChoiceGetSelectedIndex,
    Call::ChoiceSetSelectedIndex,
    Call::ChoiceGetSelectedFlags,
    Call::ChoiceSetSelectedFlags,
    Call::ChoiceGetFitPolicy,
    Call::ChoiceSetFitPolicy,
    Call::ChoiceSetFont,
    Call::ChoiceGetFont,
    Call::AlertInit,
    Call::AlertInitContents,
    Call::AlertGetDefaultTimeout,
    Call::AlertGetTimeout,
    Call::AlertSetTimeout,
    Call::AlertGetString,
    Call::AlertSetString,
    Call::AlertGetImage,
    Call::AlertSetImage,
    Call::AlertGetType,
    Call::AlertSetType,
    Call::AlertTypePlaySound,
];

pub(super) const METHOD_ALLOWANCE: usize = CALLS.len() + 3;

pub(super) fn resumable_frame(method: &MethodProgram) -> bool {
    !method.constructor
        && method
            .instructions
            .iter()
            .any(|instruction| matches!(instruction.op, Op::Form(_)))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Call {
    FormInit,
    FormInitItems,
    StringItemInit,
    StringItemInitAppearance,
    StringItemGetAppearanceMode,
    AppendItem,
    AppendString,
    AppendImage,
    Insert,
    Set,
    Size,
    Get,
    Delete,
    DeleteAll,
    GetLabel,
    SetLabel,
    ItemGetLayout,
    ItemSetLayout,
    ItemSetPreferredSize,
    ItemGetPreferredWidth,
    ItemGetPreferredHeight,
    ItemGetMinimumWidth,
    ItemGetMinimumHeight,
    GetText,
    SetText,
    StringItemSetFont,
    StringItemGetFont,
    ItemAddCommand,
    ItemRemoveCommand,
    ItemSetDefaultCommand,
    SetItemCommandListener,
    TextFieldInit,
    GetString,
    SetString,
    GetMaxSize,
    SetMaxSize,
    TextSize,
    GetCaretPosition,
    GetChars,
    SetChars,
    GetConstraints,
    SetConstraints,
    TextFieldDelete,
    TextFieldInsertString,
    TextFieldInsertChars,
    SetItemStateListener,
    ListInit,
    ListInitElements,
    ListSetTitle,
    ListSetSelectCommand,
    ChoiceGroupInit,
    ChoiceGroupInitElements,
    ChoiceAppend,
    ChoiceInsert,
    ChoiceSet,
    ChoiceDelete,
    ChoiceDeleteAll,
    ChoiceSize,
    ChoiceGetString,
    ChoiceGetImage,
    ChoiceIsSelected,
    ChoiceGetSelectedIndex,
    ChoiceSetSelectedIndex,
    ChoiceGetSelectedFlags,
    ChoiceSetSelectedFlags,
    ChoiceGetFitPolicy,
    ChoiceSetFitPolicy,
    ChoiceSetFont,
    ChoiceGetFont,
    AlertInit,
    AlertInitContents,
    AlertGetDefaultTimeout,
    AlertGetTimeout,
    AlertSetTimeout,
    AlertGetString,
    AlertSetString,
    AlertGetImage,
    AlertSetImage,
    AlertGetType,
    AlertSetType,
    AlertTypePlaySound,
}

impl Call {
    pub(super) fn owner(self) -> ClassId {
        match self {
            Self::FormInit
            | Self::FormInitItems
            | Self::AppendItem
            | Self::AppendString
            | Self::AppendImage
            | Self::Insert
            | Self::Set
            | Self::Size
            | Self::SetItemStateListener
            | Self::Get
            | Self::Delete
            | Self::DeleteAll => ClassId::Form,
            Self::StringItemInit
            | Self::StringItemInitAppearance
            | Self::StringItemGetAppearanceMode
            | Self::GetText
            | Self::SetText
            | Self::StringItemSetFont
            | Self::StringItemGetFont => ClassId::StringItem,
            Self::TextFieldInit
            | Self::GetString
            | Self::SetString
            | Self::GetMaxSize
            | Self::SetMaxSize
            | Self::TextSize
            | Self::GetCaretPosition
            | Self::GetChars
            | Self::SetChars
            | Self::GetConstraints
            | Self::SetConstraints
            | Self::TextFieldDelete
            | Self::TextFieldInsertString
            | Self::TextFieldInsertChars => ClassId::TextField,
            Self::ListInit
            | Self::ListInitElements
            | Self::ListSetTitle
            | Self::ListSetSelectCommand => ClassId::List,
            Self::ChoiceGroupInit
            | Self::ChoiceGroupInitElements
            | Self::ChoiceAppend
            | Self::ChoiceInsert
            | Self::ChoiceSet
            | Self::ChoiceDelete
            | Self::ChoiceDeleteAll
            | Self::ChoiceSize
            | Self::ChoiceGetString
            | Self::ChoiceGetImage
            | Self::ChoiceIsSelected
            | Self::ChoiceGetSelectedIndex
            | Self::ChoiceSetSelectedIndex
            | Self::ChoiceGetSelectedFlags
            | Self::ChoiceSetSelectedFlags
            | Self::ChoiceGetFitPolicy
            | Self::ChoiceSetFitPolicy
            | Self::ChoiceSetFont
            | Self::ChoiceGetFont => ClassId::ChoiceGroup,
            Self::AlertInit
            | Self::AlertInitContents
            | Self::AlertGetDefaultTimeout
            | Self::AlertGetTimeout
            | Self::AlertSetTimeout
            | Self::AlertGetString
            | Self::AlertSetString
            | Self::AlertGetImage
            | Self::AlertSetImage
            | Self::AlertGetType
            | Self::AlertSetType => ClassId::Alert,
            Self::AlertTypePlaySound => ClassId::AlertType,
            Self::GetLabel
            | Self::SetLabel
            | Self::ItemGetLayout
            | Self::ItemSetLayout
            | Self::ItemSetPreferredSize
            | Self::ItemGetPreferredWidth
            | Self::ItemGetPreferredHeight
            | Self::ItemGetMinimumWidth
            | Self::ItemGetMinimumHeight
            | Self::ItemAddCommand
            | Self::ItemRemoveCommand
            | Self::ItemSetDefaultCommand
            | Self::SetItemCommandListener => ClassId::Item,
        }
    }

    pub(super) fn signature(self) -> (&'static [u8], &'static [u8]) {
        match self {
            Self::FormInit => FORM_INIT,
            Self::FormInitItems => (
                b"<init>",
                b"(Ljava/lang/String;[Ljavax/microedition/lcdui/Item;)V",
            ),
            Self::StringItemInit => STRING_ITEM_INIT,
            Self::StringItemInitAppearance => STRING_ITEM_INIT_APPEARANCE,
            Self::StringItemGetAppearanceMode => (b"getAppearanceMode", b"()I"),
            Self::AppendItem => (b"append", b"(Ljavax/microedition/lcdui/Item;)I"),
            Self::AppendString => (b"append", b"(Ljava/lang/String;)I"),
            Self::AppendImage => (b"append", b"(Ljavax/microedition/lcdui/Image;)I"),
            Self::Insert => (b"insert", b"(ILjavax/microedition/lcdui/Item;)V"),
            Self::Set => (b"set", b"(ILjavax/microedition/lcdui/Item;)V"),
            Self::Size => (b"size", b"()I"),
            Self::Get => (b"get", b"(I)Ljavax/microedition/lcdui/Item;"),
            Self::Delete => (b"delete", b"(I)V"),
            Self::DeleteAll => (b"deleteAll", b"()V"),
            Self::GetLabel => (b"getLabel", b"()Ljava/lang/String;"),
            Self::SetLabel => (b"setLabel", b"(Ljava/lang/String;)V"),
            Self::ItemGetLayout => (b"getLayout", b"()I"),
            Self::ItemSetLayout => (b"setLayout", b"(I)V"),
            Self::ItemSetPreferredSize => (b"setPreferredSize", b"(II)V"),
            Self::ItemGetPreferredWidth => (b"getPreferredWidth", b"()I"),
            Self::ItemGetPreferredHeight => (b"getPreferredHeight", b"()I"),
            Self::ItemGetMinimumWidth => (b"getMinimumWidth", b"()I"),
            Self::ItemGetMinimumHeight => (b"getMinimumHeight", b"()I"),
            Self::GetText => (b"getText", b"()Ljava/lang/String;"),
            Self::SetText => (b"setText", b"(Ljava/lang/String;)V"),
            Self::StringItemSetFont => (b"setFont", b"(Ljavax/microedition/lcdui/Font;)V"),
            Self::StringItemGetFont => (b"getFont", b"()Ljavax/microedition/lcdui/Font;"),
            Self::ItemAddCommand => (b"addCommand", b"(Ljavax/microedition/lcdui/Command;)V"),
            Self::ItemRemoveCommand => (b"removeCommand", b"(Ljavax/microedition/lcdui/Command;)V"),
            Self::ItemSetDefaultCommand => {
                (b"setDefaultCommand", b"(Ljavax/microedition/lcdui/Command;)V")
            }
            Self::SetItemCommandListener => (
                b"setItemCommandListener",
                b"(Ljavax/microedition/lcdui/ItemCommandListener;)V",
            ),
            Self::TextFieldInit => TEXT_FIELD_INIT,
            Self::GetString => (b"getString", b"()Ljava/lang/String;"),
            Self::SetString => (b"setString", b"(Ljava/lang/String;)V"),
            Self::GetMaxSize => (b"getMaxSize", b"()I"),
            Self::SetMaxSize => (b"setMaxSize", b"(I)I"),
            Self::TextSize => (b"size", b"()I"),
            Self::GetCaretPosition => (b"getCaretPosition", b"()I"),
            Self::GetChars => (b"getChars", b"([C)I"),
            Self::SetChars => (b"setChars", b"([CII)V"),
            Self::GetConstraints => (b"getConstraints", b"()I"),
            Self::SetConstraints => (b"setConstraints", b"(I)V"),
            Self::TextFieldDelete => (b"delete", b"(II)V"),
            Self::TextFieldInsertString => (b"insert", b"(Ljava/lang/String;I)V"),
            Self::TextFieldInsertChars => (b"insert", b"([CIII)V"),
            Self::SetItemStateListener => (
                b"setItemStateListener",
                b"(Ljavax/microedition/lcdui/ItemStateListener;)V",
            ),
            Self::ChoiceGroupInit | Self::ListInit => (b"<init>", b"(Ljava/lang/String;I)V"),
            Self::ChoiceGroupInitElements | Self::ListInitElements => (
                b"<init>",
                b"(Ljava/lang/String;I[Ljava/lang/String;[Ljavax/microedition/lcdui/Image;)V",
            ),
            Self::ListSetTitle => (b"setTitle", b"(Ljava/lang/String;)V"),
            Self::ListSetSelectCommand => (b"setSelectCommand", b"(Ljavax/microedition/lcdui/Command;)V"),
            Self::ChoiceAppend => (
                b"append",
                b"(Ljava/lang/String;Ljavax/microedition/lcdui/Image;)I",
            ),
            Self::ChoiceInsert => (
                b"insert",
                b"(ILjava/lang/String;Ljavax/microedition/lcdui/Image;)V",
            ),
            Self::ChoiceSet => (
                b"set",
                b"(ILjava/lang/String;Ljavax/microedition/lcdui/Image;)V",
            ),
            Self::ChoiceDelete => (b"delete", b"(I)V"),
            Self::ChoiceDeleteAll => (b"deleteAll", b"()V"),
            Self::ChoiceSize => (b"size", b"()I"),
            Self::ChoiceGetString => (b"getString", b"(I)Ljava/lang/String;"),
            Self::ChoiceGetImage => (b"getImage", b"(I)Ljavax/microedition/lcdui/Image;"),
            Self::ChoiceIsSelected => (b"isSelected", b"(I)Z"),
            Self::ChoiceGetSelectedIndex => (b"getSelectedIndex", b"()I"),
            Self::ChoiceSetSelectedIndex => (b"setSelectedIndex", b"(IZ)V"),
            Self::ChoiceGetSelectedFlags => (b"getSelectedFlags", b"([Z)I"),
            Self::ChoiceSetSelectedFlags => (b"setSelectedFlags", b"([Z)V"),
            Self::ChoiceGetFitPolicy => (b"getFitPolicy", b"()I"),
            Self::ChoiceSetFitPolicy => (b"setFitPolicy", b"(I)V"),
            Self::ChoiceSetFont => (b"setFont", b"(ILjavax/microedition/lcdui/Font;)V"),
            Self::ChoiceGetFont => (b"getFont", b"(I)Ljavax/microedition/lcdui/Font;"),
            Self::AlertInit => (b"<init>", b"(Ljava/lang/String;)V"),
            Self::AlertInitContents => (
                b"<init>",
                b"(Ljava/lang/String;Ljava/lang/String;Ljavax/microedition/lcdui/Image;Ljavax/microedition/lcdui/AlertType;)V",
            ),
            Self::AlertGetDefaultTimeout => (b"getDefaultTimeout", b"()I"),
            Self::AlertGetTimeout => (b"getTimeout", b"()I"),
            Self::AlertSetTimeout => (b"setTimeout", b"(I)V"),
            Self::AlertGetString => (b"getString", b"()Ljava/lang/String;"),
            Self::AlertSetString => (b"setString", b"(Ljava/lang/String;)V"),
            Self::AlertGetImage => (b"getImage", b"()Ljavax/microedition/lcdui/Image;"),
            Self::AlertSetImage => (b"setImage", b"(Ljavax/microedition/lcdui/Image;)V"),
            Self::AlertGetType => (b"getType", b"()Ljavax/microedition/lcdui/AlertType;"),
            Self::AlertSetType => (b"setType", b"(Ljavax/microedition/lcdui/AlertType;)V"),
            Self::AlertTypePlaySound => (b"playSound", b"(Ljavax/microedition/lcdui/Display;)Z"),
        }
    }

    pub(super) fn parameters(self, environment: &ClassEnvironment) -> Option<Vec<ValueType>> {
        parse_reference_descriptor_in(self.signature().1, environment)
            .map(|(parameters, _)| parameters)
    }

    pub(super) fn result(self) -> Option<ValueType> {
        match self {
            Self::AppendItem
            | Self::AppendString
            | Self::AppendImage
            | Self::Size
            | Self::ItemGetLayout
            | Self::ItemGetPreferredWidth
            | Self::ItemGetPreferredHeight
            | Self::ItemGetMinimumWidth
            | Self::ItemGetMinimumHeight
            | Self::StringItemGetAppearanceMode
            | Self::AlertTypePlaySound => Some(ValueType::Int),
            Self::ChoiceAppend
            | Self::ChoiceSize
            | Self::ChoiceGetSelectedIndex
            | Self::ChoiceGetSelectedFlags
            | Self::ChoiceGetFitPolicy => Some(ValueType::Int),
            Self::AlertGetDefaultTimeout | Self::AlertGetTimeout => Some(ValueType::Int),
            Self::AlertGetImage => Some(ValueType::Reference(ClassId::Image)),
            Self::AlertGetType => Some(ValueType::Reference(ClassId::AlertType)),
            Self::ChoiceGetImage => Some(ValueType::Reference(ClassId::Image)),
            Self::ChoiceIsSelected => Some(ValueType::Int),
            Self::Get => Some(ValueType::Reference(ClassId::Item)),
            Self::GetLabel | Self::GetText | Self::GetString | Self::ChoiceGetString => {
                Some(ValueType::Reference(ClassId::String))
            }
            Self::AlertGetString => Some(ValueType::Reference(ClassId::String)),
            Self::StringItemGetFont | Self::ChoiceGetFont => {
                Some(ValueType::Reference(ClassId::Font))
            }
            Self::GetMaxSize
            | Self::SetMaxSize
            | Self::TextSize
            | Self::GetCaretPosition
            | Self::GetChars
            | Self::GetConstraints => Some(ValueType::Int),
            Self::FormInit
            | Self::FormInitItems
            | Self::StringItemInit
            | Self::StringItemInitAppearance
            | Self::TextFieldInit
            | Self::Insert
            | Self::Set
            | Self::Delete
            | Self::DeleteAll
            | Self::SetLabel
            | Self::ItemSetLayout
            | Self::ItemSetPreferredSize
            | Self::SetText
            | Self::StringItemSetFont
            | Self::ItemAddCommand
            | Self::ItemRemoveCommand
            | Self::ItemSetDefaultCommand
            | Self::SetItemCommandListener
            | Self::SetString
            | Self::SetChars
            | Self::SetConstraints
            | Self::TextFieldDelete
            | Self::TextFieldInsertString
            | Self::TextFieldInsertChars
            | Self::SetItemStateListener
            | Self::ChoiceGroupInit
            | Self::ChoiceGroupInitElements
            | Self::ListInit
            | Self::ListInitElements
            | Self::ListSetTitle
            | Self::ListSetSelectCommand
            | Self::ChoiceInsert
            | Self::ChoiceSet
            | Self::ChoiceDelete
            | Self::ChoiceDeleteAll
            | Self::ChoiceSetSelectedIndex
            | Self::ChoiceSetSelectedFlags
            | Self::ChoiceSetFitPolicy
            | Self::ChoiceSetFont
            | Self::AlertInit
            | Self::AlertInitContents
            | Self::AlertSetTimeout
            | Self::AlertSetString
            | Self::AlertSetImage
            | Self::AlertSetType => None,
        }
    }

    fn list_choice(self) -> bool {
        self.owner() == ClassId::ChoiceGroup && !self.is_constructor()
    }

    pub(super) fn belongs_to(self, owner: ClassId) -> bool {
        self.owner() == owner || owner == ClassId::List && self.list_choice()
    }

    pub(super) fn is_constructor(self) -> bool {
        matches!(
            self,
            Self::FormInit
                | Self::FormInitItems
                | Self::StringItemInit
                | Self::StringItemInitAppearance
                | Self::TextFieldInit
                | Self::ChoiceGroupInit
                | Self::ChoiceGroupInitElements
                | Self::ListInit
                | Self::ListInitElements
                | Self::AlertInit
                | Self::AlertInitContents
        )
    }

    pub(super) fn can_throw(self, class: ClassId) -> bool {
        match self {
            Self::FormInitItems | Self::AppendItem => matches!(
                class,
                ClassId::NullPointerException | ClassId::IllegalStateException
            ),
            Self::AppendString | Self::AppendImage | Self::AlertTypePlaySound => {
                class == ClassId::NullPointerException
            }
            Self::StringItemInitAppearance | Self::ItemSetLayout | Self::ItemSetPreferredSize => {
                class == ClassId::IllegalArgumentException
            }
            Self::Insert | Self::Set => matches!(
                class,
                ClassId::IndexOutOfBoundsException
                    | ClassId::NullPointerException
                    | ClassId::IllegalStateException
            ),
            Self::Get | Self::Delete => class == ClassId::IndexOutOfBoundsException,
            Self::TextFieldInit | Self::SetString | Self::SetMaxSize | Self::SetConstraints => {
                class == ClassId::IllegalArgumentException
            }
            Self::GetChars => matches!(
                class,
                ClassId::NullPointerException | ClassId::ArrayIndexOutOfBoundsException
            ),
            Self::SetChars => matches!(
                class,
                ClassId::IllegalArgumentException | ClassId::ArrayIndexOutOfBoundsException
            ),
            Self::TextFieldDelete => matches!(
                class,
                ClassId::IllegalArgumentException | ClassId::StringIndexOutOfBoundsException
            ),
            Self::TextFieldInsertString => matches!(
                class,
                ClassId::IllegalArgumentException | ClassId::NullPointerException
            ),
            Self::TextFieldInsertChars => matches!(
                class,
                ClassId::IllegalArgumentException
                    | ClassId::NullPointerException
                    | ClassId::ArrayIndexOutOfBoundsException
            ),
            Self::ChoiceGroupInit | Self::ListInit => class == ClassId::IllegalArgumentException,
            Self::ChoiceGroupInitElements | Self::ListInitElements => matches!(
                class,
                ClassId::IllegalArgumentException | ClassId::NullPointerException
            ),
            Self::ChoiceAppend => class == ClassId::NullPointerException,
            Self::ChoiceInsert | Self::ChoiceSet => matches!(
                class,
                ClassId::IndexOutOfBoundsException | ClassId::NullPointerException
            ),
            Self::ChoiceDelete
            | Self::ChoiceGetString
            | Self::ChoiceGetImage
            | Self::ChoiceIsSelected
            | Self::ChoiceSetSelectedIndex
            | Self::ChoiceSetFont
            | Self::ChoiceGetFont => class == ClassId::IndexOutOfBoundsException,
            Self::ChoiceGetSelectedFlags | Self::ChoiceSetSelectedFlags => matches!(
                class,
                ClassId::IllegalArgumentException | ClassId::NullPointerException
            ),
            Self::ChoiceSetFitPolicy => class == ClassId::IllegalArgumentException,
            Self::AlertSetTimeout => class == ClassId::IllegalArgumentException,
            Self::ItemAddCommand => class == ClassId::NullPointerException,
            Self::FormInit
            | Self::StringItemInit
            | Self::StringItemGetAppearanceMode
            | Self::Size
            | Self::DeleteAll
            | Self::GetLabel
            | Self::SetLabel
            | Self::ItemGetLayout
            | Self::ItemGetPreferredWidth
            | Self::ItemGetPreferredHeight
            | Self::ItemGetMinimumWidth
            | Self::ItemGetMinimumHeight
            | Self::GetText
            | Self::SetText
            | Self::StringItemSetFont
            | Self::StringItemGetFont
            | Self::ItemRemoveCommand
            | Self::ItemSetDefaultCommand
            | Self::SetItemCommandListener
            | Self::GetString
            | Self::GetMaxSize
            | Self::TextSize
            | Self::GetCaretPosition
            | Self::GetConstraints
            | Self::SetItemStateListener
            | Self::ChoiceDeleteAll
            | Self::ChoiceSize
            | Self::ChoiceGetSelectedIndex
            | Self::ChoiceGetFitPolicy
            | Self::AlertInit
            | Self::AlertInitContents
            | Self::AlertGetDefaultTimeout
            | Self::AlertGetTimeout
            | Self::AlertGetString
            | Self::AlertSetString
            | Self::AlertGetImage
            | Self::AlertSetImage
            | Self::AlertGetType
            | Self::AlertSetType
            | Self::ListSetTitle
            | Self::ListSetSelectCommand => false,
        }
    }
}

pub(super) fn is_class(class: ClassId) -> bool {
    matches!(
        class,
        ClassId::Screen
            | ClassId::Form
            | ClassId::Item
            | ClassId::StringItem
            | ClassId::TextField
            | ClassId::ItemStateListener
            | ClassId::ChoiceGroup
            | ClassId::List
            | ClassId::Choice
            | ClassId::Alert
            | ClassId::AlertType
    )
}

pub(super) fn register_classes(
    environment: &mut ClassEnvironment,
    text_fields: bool,
    choices: bool,
    alerts: bool,
) {
    for (id, name, superclass, access_flags) in [
        (ClassId::Screen, SCREEN_NAME, ClassId::Displayable, 0x0401),
        (ClassId::Form, FORM_NAME, ClassId::Screen, 0x0001),
        (ClassId::Item, ITEM_NAME, ClassId::Object, 0x0401),
        (ClassId::StringItem, STRING_ITEM_NAME, ClassId::Item, 0x0001),
        (ClassId::TextField, TEXT_FIELD_NAME, ClassId::Item, 0x0001),
        (
            ClassId::ItemStateListener,
            ITEM_STATE_LISTENER_NAME,
            ClassId::Object,
            0x0601,
        ),
    ] {
        if !text_fields && id == ClassId::TextField
            || !text_fields && !choices && id == ClassId::ItemStateListener
        {
            continue;
        }
        environment.by_name.insert(name.to_vec(), id);
        environment.bootstrap.push(ClassInfo {
            id,
            name: name.to_vec(),
            access_flags,
            superclass: Some(superclass),
            interfaces: Vec::new(),
            is_interface: access_flags & 0x0200 != 0,
            is_abstract: access_flags & 0x0400 != 0,
            instance_field_count: 0,
            instance_layout: Vec::new(),
            declared_fields: Vec::new(),
            methods: Vec::new(),
        });
    }
    if choices {
        environment
            .by_name
            .insert(CHOICE_NAME.to_vec(), ClassId::Choice);
        environment.bootstrap.push(ClassInfo {
            id: ClassId::Choice,
            name: CHOICE_NAME.to_vec(),
            access_flags: 0x0601,
            superclass: Some(ClassId::Object),
            interfaces: Vec::new(),
            is_interface: true,
            is_abstract: true,
            instance_field_count: 0,
            instance_layout: Vec::new(),
            declared_fields: Vec::new(),
            methods: Vec::new(),
        });
        environment
            .by_name
            .insert(CHOICE_GROUP_NAME.to_vec(), ClassId::ChoiceGroup);
        environment.bootstrap.push(ClassInfo {
            id: ClassId::ChoiceGroup,
            name: CHOICE_GROUP_NAME.to_vec(),
            access_flags: 0x0001,
            superclass: Some(ClassId::Item),
            interfaces: vec![ClassId::Choice],
            is_interface: false,
            is_abstract: false,
            instance_field_count: 0,
            instance_layout: Vec::new(),
            declared_fields: Vec::new(),
            methods: Vec::new(),
        });
    }
    if alerts {
        for (id, name, superclass) in [
            (ClassId::AlertType, ALERT_TYPE_NAME, ClassId::Object),
            (ClassId::Alert, ALERT_NAME, ClassId::Screen),
        ] {
            environment.by_name.insert(name.to_vec(), id);
            environment.bootstrap.push(ClassInfo {
                id,
                name: name.to_vec(),
                access_flags: 0x0001,
                superclass: Some(superclass),
                interfaces: Vec::new(),
                is_interface: false,
                is_abstract: false,
                instance_field_count: 0,
                instance_layout: Vec::new(),
                declared_fields: Vec::new(),
                methods: Vec::new(),
            });
        }
    }
}

pub(super) fn register_methods(environment: &mut ClassEnvironment) {
    if environment.class(ClassId::Form).is_none()
        || environment.class(ClassId::StringItem).is_none()
    {
        return;
    }
    for (owner, name, descriptor, access_flags) in [
        (
            ClassId::Screen,
            b"<init>".as_slice(),
            b"()V".as_slice(),
            0x0004,
        ),
        (ClassId::Item, b"<init>", b"()V", 0x0004),
    ] {
        declare(environment, owner, name, descriptor, access_flags);
    }
    if environment.class(ClassId::ItemStateListener).is_some() {
        declare(
            environment,
            ClassId::ItemStateListener,
            ITEM_STATE_CHANGED.0,
            ITEM_STATE_CHANGED.1,
            0x0401,
        );
    }
    if environment.class(ClassId::Choice).is_some() {
        for &(name, descriptor) in CHOICE_METHODS {
            declare(environment, ClassId::Choice, name, descriptor, 0x0401);
        }
    }
    if environment.class(ClassId::AlertType).is_some() {
        declare(environment, ClassId::AlertType, b"<init>", b"()V", 0x0004);
    }
    for &call in CALLS {
        if environment.class(call.owner()).is_none()
            || call == Call::SetItemStateListener
                && environment.class(ClassId::ItemStateListener).is_none()
            || matches!(
                call,
                Call::ItemAddCommand | Call::ItemRemoveCommand | Call::ItemSetDefaultCommand
            ) && environment.class(ClassId::Command).is_none()
            || call == Call::SetItemCommandListener
                && environment
                    .id_for_name(b"javax/microedition/lcdui/ItemCommandListener")
                    .is_none()
            || call == Call::AlertTypePlaySound && environment.class(ClassId::Display).is_none()
            || matches!(call, Call::ChoiceSetFont | Call::ChoiceGetFont)
                && environment.class(ClassId::Font).is_none()
        {
            continue;
        }
        let (name, descriptor) = call.signature();
        declare(environment, call.owner(), name, descriptor, 0x0001);
        if call.list_choice() && environment.class(ClassId::List).is_some() {
            declare(environment, ClassId::List, name, descriptor, 0x0001);
        }
    }
}

pub(super) fn install_item_fields(
    environment: &mut ClassEnvironment,
    fields: &mut Vec<FieldProgram>,
) -> Result<(), PrepareError> {
    if environment.class(ClassId::Item).is_none()
        || !environment
            .users
            .iter()
            .any(|class| environment.is_class_assignable(class.id, ClassId::Item))
    {
        return Ok(());
    }
    let specs: &[(&[u8], &[u8], ValueType)] = &[
        (
            b"vm$owner",
            b"Ljavax/microedition/lcdui/Form;",
            ValueType::Reference(ClassId::Form),
        ),
        (
            b"vm$label",
            b"Ljava/lang/String;",
            ValueType::Reference(ClassId::String),
        ),
        (b"vm$layout", b"I", ValueType::Int),
    ];
    if fields.len() + specs.len() > environment.bundle_limits().fields {
        return Err(error(
            0,
            PrepareErrorKind::UnsupportedMethod("field count limit"),
        ));
    }
    fields
        .try_reserve(specs.len())
        .map_err(|_| error(0, PrepareErrorKind::AllocationFailed))?;
    for &(name, descriptor, value_type) in specs {
        let slot = environment
            .class(ClassId::Item)
            .expect("Item class")
            .instance_field_count;
        let id = fields.len();
        fields.push(FieldProgram {
            owner: ClassId::Item,
            name: name.to_vec(),
            descriptor: descriptor.to_vec(),
            value_type,
            constant_value: None,
            access_flags: 0x0002,
            is_static: false,
            slot,
        });
        let item = environment.class_mut(ClassId::Item).unwrap();
        item.declared_fields.push(id);
        item.instance_layout.push(id);
        item.instance_field_count += 1;
    }
    inherit_bootstrap_fields(
        environment,
        ClassId::Item,
        &[
            ClassId::StringItem,
            ClassId::TextField,
            ClassId::ChoiceGroup,
        ],
    );
    rebuild_instance_layouts(environment, fields)
}

fn declare(
    environment: &mut ClassEnvironment,
    owner: ClassId,
    name: &[u8],
    descriptor: &[u8],
    access_flags: u16,
) {
    environment
        .class_mut(owner)
        .expect("Form binding class")
        .methods
        .push(MethodDeclaration {
            name: name.to_vec(),
            descriptor: descriptor.to_vec(),
            access_flags,
            program_method: None,
        });
}

pub(super) fn enqueue_builtin(
    owner: ClassId,
    index: usize,
    queue: &mut BundleMethodQueue<'_, '_>,
    pc: usize,
) -> Result<usize, PrepareError> {
    let declaration = queue
        .environment
        .class(owner)
        .and_then(|class| class.methods.get(index))
        .cloned()
        .ok_or_else(|| error(pc, PrepareErrorKind::UnresolvedMethod))?;
    if declaration.access_flags & 0x0400 != 0 {
        return Err(error(pc, PrepareErrorKind::UnresolvedMethod));
    }
    if let Some(id) = declaration.program_method {
        return Ok(id);
    }

    let method = if declaration.name == b"<init>" && declaration.descriptor == b"()V" {
        let parent = match owner {
            ClassId::Screen => {
                let index = queue
                    .environment
                    .class(ClassId::Displayable)
                    .and_then(|class| {
                        class.methods.iter().position(|method| {
                            method.name == b"<init>" && method.descriptor == b"()V"
                        })
                    })
                    .ok_or_else(|| error(pc, PrepareErrorKind::UnresolvedMethod))?;
                ui::enqueue_builtin(ClassId::Displayable, index, queue, pc)?
            }
            ClassId::Item => 1,
            ClassId::Alert => {
                let index = queue
                    .environment
                    .class(ClassId::Screen)
                    .and_then(|class| {
                        class.methods.iter().position(|method| {
                            method.name == b"<init>" && method.descriptor == b"()V"
                        })
                    })
                    .ok_or_else(|| error(pc, PrepareErrorKind::UnresolvedMethod))?;
                enqueue_builtin(ClassId::Screen, index, queue, pc)?
            }
            ClassId::AlertType => 1,
            _ => return Err(error(pc, PrepareErrorKind::UnresolvedMethod)),
        };
        let mut method = bootstrap_super_constructor(owner, parent);
        method.access_flags = declaration.access_flags;
        method
    } else {
        let call = CALLS
            .iter()
            .copied()
            .find(|call| {
                call.belongs_to(owner)
                    && call.signature()
                        == (
                            declaration.name.as_slice(),
                            declaration.descriptor.as_slice(),
                        )
            })
            .ok_or_else(|| error(pc, PrepareErrorKind::UnresolvedMethod))?;
        if call.is_constructor() {
            let parent_owner = match call {
                Call::FormInit | Call::FormInitItems | Call::ListInit | Call::ListInitElements => {
                    ClassId::Screen
                }
                Call::StringItemInit
                | Call::StringItemInitAppearance
                | Call::TextFieldInit
                | Call::ChoiceGroupInit
                | Call::ChoiceGroupInitElements => ClassId::Item,
                Call::AlertInit | Call::AlertInitContents => ClassId::Screen,
                _ => unreachable!("non-constructor Form call"),
            };
            let parent = queue
                .environment
                .class(parent_owner)
                .and_then(|class| {
                    class
                        .methods
                        .iter()
                        .position(|method| method.name == b"<init>" && method.descriptor == b"()V")
                })
                .ok_or_else(|| error(pc, PrepareErrorKind::UnresolvedMethod))?;
            let parent = enqueue_builtin(parent_owner, parent, queue, pc)?;
            let parameters = call
                .parameters(queue.environment)
                .ok_or_else(|| error(pc, PrepareErrorKind::UnresolvedMethod))?;
            constructor_method(call, parent, declaration.access_flags, parameters)
        } else {
            let parameters = call
                .parameters(queue.environment)
                .ok_or_else(|| error(pc, PrepareErrorKind::UnresolvedMethod))?;
            call_method(owner, call, declaration.access_flags, parameters)
        }
    };

    queue
        .methods
        .try_reserve(1)
        .map_err(|_| error(pc, PrepareErrorKind::AllocationFailed))?;
    let id = queue.methods.len();
    queue.methods.push(Some(method));
    queue
        .environment
        .class_mut(owner)
        .expect("Form binding owner")
        .methods[index]
        .program_method = Some(id);
    Ok(id)
}

fn constructor_method(
    call: Call,
    parent: usize,
    access_flags: u16,
    parameters: Vec<ValueType>,
) -> MethodProgram {
    let mut instructions = vec![
        Instruction {
            pc: 0,
            op: Op::LoadReference(0),
        },
        Instruction {
            pc: 1,
            op: Op::Call(parent),
        },
        Instruction {
            pc: 2,
            op: Op::LoadReference(0),
        },
    ];
    let mut local = 1;
    for &parameter in &parameters {
        instructions.push(Instruction {
            pc: instructions.len(),
            op: load_op(parameter, local),
        });
        local += parameter.local_slots();
    }
    instructions.push(Instruction {
        pc: instructions.len(),
        op: Op::Form(call),
    });
    instructions.push(Instruction {
        pc: instructions.len(),
        op: Op::ReturnVoid,
    });
    MethodProgram {
        code_len: instructions.len(),
        instructions,
        max_stack: local,
        max_locals: local,
        parameters,
        return_type: ReturnType::Void,
        owner: call.owner(),
        access_flags,
        is_static: false,
        constructor: true,
        name: b"<init>".to_vec(),
        descriptor: call.signature().1.to_vec(),
        exception_handlers: Vec::new(),
        native_hook: None,
        switches: Vec::new(),
    }
}

fn call_method(
    owner: ClassId,
    call: Call,
    access_flags: u16,
    parameters: Vec<ValueType>,
) -> MethodProgram {
    let (name, descriptor) = call.signature();
    let mut instructions = vec![Instruction {
        pc: 0,
        op: Op::LoadReference(0),
    }];
    let mut local = 1;
    for &parameter in &parameters {
        instructions.push(Instruction {
            pc: instructions.len(),
            op: load_op(parameter, local),
        });
        local += parameter.local_slots();
    }
    instructions.push(Instruction {
        pc: instructions.len(),
        op: Op::Form(call),
    });
    let result = call.result();
    instructions.push(Instruction {
        pc: instructions.len(),
        op: match result {
            None => Op::ReturnVoid,
            Some(ValueType::Int) => Op::ReturnInt,
            Some(ValueType::Reference(_)) => Op::ReturnReference,
            Some(ValueType::Long | ValueType::Float | ValueType::Double) => {
                unreachable!("Form result")
            }
        },
    });
    MethodProgram {
        code_len: instructions.len(),
        instructions,
        max_stack: local,
        max_locals: local,
        parameters,
        return_type: match result {
            None => ReturnType::Void,
            Some(ValueType::Int) => ReturnType::Int,
            Some(ValueType::Reference(class)) => ReturnType::Reference(class),
            Some(ValueType::Long | ValueType::Float | ValueType::Double) => {
                unreachable!("Form result")
            }
        },
        owner,
        access_flags,
        is_static: false,
        constructor: false,
        name: name.to_vec(),
        descriptor: descriptor.to_vec(),
        exception_handlers: Vec::new(),
        native_hook: None,
        switches: Vec::new(),
    }
}

fn load_op(value_type: ValueType, local: usize) -> Op {
    match value_type {
        ValueType::Int => Op::LoadInt(local),
        ValueType::Reference(_) => Op::LoadReference(local),
        ValueType::Long | ValueType::Float | ValueType::Double => unreachable!("Form parameter"),
    }
}
