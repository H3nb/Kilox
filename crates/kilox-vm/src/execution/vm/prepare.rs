// SPDX-License-Identifier: GPL-3.0-only

mod calls;
mod descriptors;
mod reference;
mod reference_rewrite;

use super::*;

pub(in crate::execution) use descriptors::*;

impl IntProgram {
    pub fn uses_midlet_app_property(&self) -> bool {
        self.methods
            .iter()
            .flat_map(|method| &method.instructions)
            .any(|instruction| {
                matches!(
                    MidpCall::resolve(instruction.op, &self.class_environment),
                    Some(MidpCall::MidletAppProperty(..))
                )
            })
    }

    /// Prepare one static `()I` root from a closed set of exact class files.
    /// Class inputs are ordered by internal name before preparation.
    pub fn prepare_class_bundle_from_bytes(
        class_files: &[&[u8]],
        entry_class: &[u8],
        entry_name: &[u8],
        entry_descriptor: &[u8],
    ) -> Result<Self, ReferenceProgramError> {
        Self::prepare_class_bundle_from_bytes_with_classlibs(
            class_files,
            entry_class,
            entry_name,
            entry_descriptor,
            &[ClasslibBundle::Cldc],
        )
    }

    pub fn prepare_class_bundle_from_bytes_with_classlibs(
        class_files: &[&[u8]],
        entry_class: &[u8],
        entry_name: &[u8],
        entry_descriptor: &[u8],
        classlibs: &[ClasslibBundle],
    ) -> Result<Self, ReferenceProgramError> {
        let roots = [(entry_class, entry_name, entry_descriptor)];
        Self::prepare_class_bundle_inner(
            class_files.iter().map(|bytes| (*bytes, None)),
            &roots,
            &[],
            BundleMode::Singleton,
            classlibs,
        )
    }

    /// Prepare ordered static `()I` roots from one shared closed class bundle.
    pub fn prepare_scheduler_bundle_from_bytes(
        class_files: &[&[u8]],
        entries: &[(&[u8], &[u8], &[u8])],
    ) -> Result<Self, ReferenceProgramError> {
        Self::prepare_scheduler_bundle_from_bytes_with_classlibs(
            class_files,
            entries,
            &[ClasslibBundle::Cldc],
        )
    }

    pub fn prepare_scheduler_bundle_from_bytes_with_classlibs(
        class_files: &[&[u8]],
        entries: &[(&[u8], &[u8], &[u8])],
        classlibs: &[ClasslibBundle],
    ) -> Result<Self, ReferenceProgramError> {
        Self::prepare_class_bundle_inner(
            class_files.iter().map(|bytes| (*bytes, None)),
            entries,
            &[],
            BundleMode::Scheduler,
            classlibs,
        )
    }

    /// Prepare an explicitly named root from the JAR's closed class bundle.
    ///
    /// Class paths must match their declared internal names byte for byte.
    pub fn prepare_class_bundle_from_jar(
        jar: &[u8],
        entry_class: &[u8],
        entry_name: &[u8],
        entry_descriptor: &[u8],
    ) -> Result<Self, PackageProgramError> {
        Self::prepare_class_bundle_from_jar_with_classlibs(
            jar,
            entry_class,
            entry_name,
            entry_descriptor,
            &[ClasslibBundle::Cldc],
        )
    }

    pub fn prepare_class_bundle_from_jar_with_classlibs(
        jar: &[u8],
        entry_class: &[u8],
        entry_name: &[u8],
        entry_descriptor: &[u8],
        classlibs: &[ClasslibBundle],
    ) -> Result<Self, PackageProgramError> {
        let archive = PackageArchive::open(jar).map_err(PackageProgramError::Archive)?;
        Self::prepare_jar_bundle_inner(
            &archive,
            &[(entry_class, entry_name, entry_descriptor)],
            &[],
            BundleMode::Singleton,
            classlibs,
        )
    }

    /// Prepare ordered, explicitly named roots sharing one JAR class bundle.
    pub fn prepare_scheduler_bundle_from_jar(
        jar: &[u8],
        entries: &[(&[u8], &[u8], &[u8])],
    ) -> Result<Self, PackageProgramError> {
        Self::prepare_scheduler_bundle_from_jar_with_classlibs(
            jar,
            entries,
            &[ClasslibBundle::Cldc],
        )
    }

    pub fn prepare_scheduler_bundle_from_jar_with_classlibs(
        jar: &[u8],
        entries: &[(&[u8], &[u8], &[u8])],
        classlibs: &[ClasslibBundle],
    ) -> Result<Self, PackageProgramError> {
        let archive = PackageArchive::open(jar).map_err(PackageProgramError::Archive)?;
        Self::prepare_jar_bundle_inner(&archive, entries, &[], BundleMode::Scheduler, classlibs)
    }

    pub fn prepare_session_bundle_from_archive(
        archive: &PackageArchive<'_>,
        entries: &[(&[u8], &[u8], &[u8])],
        callbacks: &[CallbackEntry<'_>],
    ) -> Result<Self, PackageProgramError> {
        Self::prepare_session_bundle_from_archive_with_classlibs(
            archive,
            entries,
            callbacks,
            &[ClasslibBundle::Cldc],
        )
    }

    pub fn prepare_session_bundle_from_archive_with_classlibs(
        archive: &PackageArchive<'_>,
        entries: &[(&[u8], &[u8], &[u8])],
        callbacks: &[CallbackEntry<'_>],
        classlibs: &[ClasslibBundle],
    ) -> Result<Self, PackageProgramError> {
        Self::prepare_jar_bundle_inner(archive, entries, callbacks, BundleMode::Session, classlibs)
    }

    pub fn prepare_constructor_bundle_from_archive(
        archive: &PackageArchive<'_>,
        receiver_class: &[u8],
        callbacks: &[CallbackEntry<'_>],
    ) -> Result<Self, PackageProgramError> {
        Self::prepare_constructor_bundle_from_archive_with_classlibs(
            archive,
            receiver_class,
            callbacks,
            &[ClasslibBundle::Cldc],
        )
    }

    pub fn prepare_constructor_bundle_from_archive_with_classlibs(
        archive: &PackageArchive<'_>,
        receiver_class: &[u8],
        callbacks: &[CallbackEntry<'_>],
        classlibs: &[ClasslibBundle],
    ) -> Result<Self, PackageProgramError> {
        Self::prepare_jar_bundle_inner(
            archive,
            &[(receiver_class, b"<init>", b"()V")],
            callbacks,
            BundleMode::ConstructorSession,
            classlibs,
        )
    }

    pub fn prepare_midlet_bundle_from_archive(
        archive: &PackageArchive<'_>,
        receiver_class: &[u8],
    ) -> Result<Self, PackageProgramError> {
        Self::prepare_midlet_bundle_from_archive_with_classlibs(
            archive,
            receiver_class,
            &[ClasslibBundle::Cldc],
        )
    }

    pub fn prepare_midlet_bundle_from_archive_with_classlibs(
        archive: &PackageArchive<'_>,
        receiver_class: &[u8],
        classlibs: &[ClasslibBundle],
    ) -> Result<Self, PackageProgramError> {
        let callbacks = [
            (b"startApp".as_slice(), b"()V".as_slice()),
            (b"pauseApp", b"()V"),
            (b"destroyApp", b"(Z)V"),
        ]
        .map(|(name, descriptor)| CallbackEntry {
            receiver_class,
            name,
            descriptor,
        });
        Self::prepare_jar_bundle_inner(
            archive,
            &[(receiver_class, b"<init>", b"()V")],
            &callbacks,
            BundleMode::MidletSession,
            classlibs,
        )
    }

    pub(in crate::execution) fn prepare_jar_bundle_inner(
        archive: &PackageArchive<'_>,
        roots: &[(&[u8], &[u8], &[u8])],
        callbacks: &[CallbackEntry<'_>],
        mode: BundleMode,
        classlibs: &[ClasslibBundle],
    ) -> Result<Self, PackageProgramError> {
        diagnostics::clear_prepare_detail();
        let mut class_inputs = Vec::new();
        let limits = BundleLimits::for_midlet(mode == BundleMode::MidletSession);
        let mut remaining = limits.class_bytes;
        for path in archive.names() {
            let Some(name) = path.strip_suffix(".class") else {
                continue;
            };
            if class_inputs.len() == limits.classes {
                return Err(PackageProgramError::Program(
                    ReferenceProgramError::InputTooLarge,
                ));
            }
            let bytes = archive
                .read_bounded(path, remaining)
                .map_err(|err| {
                    diagnostics::record_class_read_error(path, err);
                    PackageProgramError::Archive(err)
                })?
                .ok_or_else(|| {
                    diagnostics::record_class_read_error(path, ArchiveError::Malformed);
                    PackageProgramError::Archive(ArchiveError::Malformed)
                })?;
            // Some commercial MIDlet JARs bundle non-class data resources whose
            // filenames happen to end in `.class` (missing the 0xCAFEBABE magic).
            if mode == BundleMode::MidletSession && !bytes.starts_with(&[0xca, 0xfe, 0xba, 0xbe]) {
                continue;
            }
            remaining -= bytes.len();
            class_inputs.push((bytes, name.as_bytes()));
        }
        Self::prepare_class_bundle_inner(
            class_inputs
                .iter()
                .map(|(bytes, name)| (bytes.as_ref(), Some(*name))),
            roots,
            callbacks,
            mode,
            classlibs,
        )
        .map_err(PackageProgramError::Program)
    }

    pub(in crate::execution) fn prepare_class_bundle_inner<'a>(
        class_bytes: impl ExactSizeIterator<Item = (&'a [u8], Option<&'a [u8]>)> + Clone,
        roots: &[(&[u8], &[u8], &[u8])],
        callbacks: &[CallbackEntry<'_>],
        mode: BundleMode,
        classlibs: &[ClasslibBundle],
    ) -> Result<Self, ReferenceProgramError> {
        diagnostics::clear_prepare_detail();
        let limits = BundleLimits::for_midlet(mode == BundleMode::MidletSession);
        let root_count = match mode {
            BundleMode::Singleton | BundleMode::ConstructorSession | BundleMode::MidletSession => {
                1..=1
            }
            BundleMode::Scheduler | BundleMode::Session => 2..=MAX_THREADS,
        };
        if class_bytes.len() == 0
            || class_bytes.len() > limits.classes
            || !root_count.contains(&roots.len())
            || callbacks.len() > MAX_CALLBACK_ENTRIES
            || callbacks.iter().any(|callback| {
                callback.receiver_class.len() > usize::from(u16::MAX)
                    || callback.name.len() > usize::from(u16::MAX)
                    || callback.descriptor.len() > usize::from(u16::MAX)
            })
            || roots.iter().any(|(class, name, descriptor)| {
                class.len() > usize::from(u16::MAX)
                    || name.len() > usize::from(u16::MAX)
                    || descriptor.len() > usize::from(u16::MAX)
            })
        {
            return Err(ReferenceProgramError::InputTooLarge);
        }
        let total_source_bytes = class_bytes
            .clone()
            .try_fold(0usize, |total, (bytes, _)| total.checked_add(bytes.len()));
        if total_source_bytes.is_none_or(|total| total > limits.class_bytes) {
            return Err(ReferenceProgramError::InputTooLarge);
        }
        let classes =
            lazy_link::collect_parsed_classes(class_bytes, mode == BundleMode::MidletSession)?;
        let mut callback_order = callbacks.to_vec();
        callback_order.sort_unstable();
        if callback_order.windows(2).any(|pair| pair[0] == pair[1]) {
            return Err(ReferenceProgramError::Prepare(error(
                0,
                PrepareErrorKind::UnsupportedMethod("duplicate callback entry"),
            )));
        }
        prepare_bundle_program_with_classlibs(&classes, roots, &callback_order, mode, classlibs)
            .map_err(ReferenceProgramError::Prepare)
    }

    pub(in crate::execution) fn launch_constructor(&self) -> Option<&MethodProgram> {
        let [entry] = self.entries.as_slice() else {
            return None;
        };
        self.methods.get(*entry).filter(|method| method.constructor)
    }

    pub fn code_len(&self) -> usize {
        self.methods[self.entry].code_len
    }
}
