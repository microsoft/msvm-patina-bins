//! MSVM Configuration
//!
//! These definitions must be kept in sync with
//! MsvmPkg/Include/Guid/PatinaConfigHob.h
//!
//! Copyright (c) Microsoft Corporation.
//! SPDX-License-Identifier: Apache-2.0
//!

use core::ffi::c_void;
use patina::{
    BinaryGuid,
    error::EfiError,
    pi::hob::{Hob, PhaseHandoffInformationTable},
};
use zerocopy::{FromBytes, Immutable, KnownLayout, Ref};

const MSVM_PATINA_CONFIG_HOB_GUID: BinaryGuid =
    BinaryGuid::from_fields(0x1feb5a86, 0x7695, 0x4a5c, 0x93, 0x49, &[0x7d, 0x24, 0x3a, 0x43, 0x99, 0x49]);

const MSVM_PATINA_CONFIG_HOB_VERSION_MAJOR: u32 = 1;
const MSVM_PATINA_CONFIG_HOB_VERSION_MINOR: u32 = 0;

/// This must match the configuration structure in mu_msvm
/// #pragma pack(push, 1)
/// typedef struct _MSVM_PATINA_CONFIG {
///   UINT32                  VersionMajor;
///   UINT32                  VersionMinor;
/// #if defined (MDE_CPU_AARCH64)
///   EFI_PHYSICAL_ADDRESS    GicDistributorBase;
///   EFI_PHYSICAL_ADDRESS    GicRedistributorBase;
/// #endif
/// } MSVM_PATINA_CONFIG;
/// #pragma pack(pop)
#[repr(C, packed)]
#[derive(Clone, Copy, Debug, Default, FromBytes, KnownLayout, Immutable)]
pub struct MsvmPatinaConfig {
    /// Config structure version info.
    pub version: MsvmPatinaConfigVersion,
    /// Base address of the GIC distributor (AArch64 only).
    #[cfg(target_arch = "aarch64")]
    pub gic_distributor_base: patina::standard::efi::PhysicalAddress,
    /// Base address of the GIC redistributor (AArch64 only).
    #[cfg(target_arch = "aarch64")]
    pub gic_redistributor_base: patina::standard::efi::PhysicalAddress,
}

/// The version prefix common to every revision of [`MsvmPatinaConfig`].
///
/// This is parsed on its own so that the version can be validated before the rest of the
/// payload is interpreted, regardless of how large the producer's structure is.
#[repr(C, packed)]
#[derive(Clone, Copy, Debug, Default, FromBytes, KnownLayout, Immutable)]
pub struct MsvmPatinaConfigVersion {
    /// Major version of the MSVM Patina Config structure.
    pub version_major: u32,
    /// Minor version of the MSVM Patina Config structure.
    pub version_minor: u32,
}

impl MsvmPatinaConfig {
    /// Find the MSVM Patina Config HOB in the given HOB list and returns it.
    ///
    /// # Safety
    /// The caller must provide a valid physical HOB list pointer.
    pub unsafe fn from_hob_list(hob_list: *const c_void) -> Result<Self, EfiError> {
        debug_assert!(!hob_list.is_null(), "Cannot initialize MsvmPatinaConfig from null HOB list");
        let hob_list_info =
            // SAFETY: The caller must provide a valid physical HOB list pointer.
            unsafe { (hob_list as *const PhaseHandoffInformationTable).as_ref() }.ok_or_else(|| {
                log::error!("Could not find MSVM Patina Config HOB due to null hob list.");
                EfiError::InvalidParameter
            })?;
        let hob_list = Hob::Handoff(hob_list_info);
        for hob in &hob_list {
            if let Hob::GuidHob(guid_hob, data) = hob
                && guid_hob.name == MSVM_PATINA_CONFIG_HOB_GUID
            {
                let (version, _) = Ref::<_, MsvmPatinaConfigVersion>::from_prefix(data).map_err(|_| {
                    log::error!("MSVM Patina Config HOB payload is too small to contain a version");
                    EfiError::InvalidParameter
                })?;

                if version.version_major != MSVM_PATINA_CONFIG_HOB_VERSION_MAJOR {
                    log::error!("MSVM Patina Config HOB has incorrect major version");
                    return Err(EfiError::InvalidParameter);
                }

                // While the minor version is 0 clippy will complain, but leave the logic here for when
                // the minor is incremented
                #[allow(clippy::absurd_extreme_comparisons)]
                if version.version_minor < MSVM_PATINA_CONFIG_HOB_VERSION_MINOR {
                    log::error!("MSVM Patina Config HOB has lower minor version, cannot interpret");
                    return Err(EfiError::InvalidParameter);
                }

                // A producer with a higher minor version may append trailing fields that this
                // consumer does not know about, so only the known prefix is interpreted.
                let (config, _) = Ref::<_, MsvmPatinaConfig>::from_prefix(data).map_err(|_| {
                    log::error!("MSVM Patina Config HOB payload is smaller than its declared version requires");
                    EfiError::InvalidParameter
                })?;

                return Ok(*config);
            }
        }

        Err(EfiError::NotFound)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::mem::{align_of, size_of};
    use patina::pi::{
        BootMode,
        hob::{END_OF_HOB_LIST, GUID_EXTENSION, GuidHob, HANDOFF, HobHeader},
    };

    const OTHER_HOB_GUID: BinaryGuid =
        BinaryGuid::from_fields(0x1111_2222, 0x3333, 0x4444, 0x55, 0x66, &[0x77, 0x88, 0x99, 0xaa, 0xbb, 0xcc]);

    // UEFI PI HOBs require 8-byte alignment so HobIter::next() can advance by HobHeader.length.
    #[repr(C, align(8))]
    struct TestHobBuffer {
        bytes: [u8; 256],
        len: usize,
    }

    impl TestHobBuffer {
        fn new() -> Self {
            const {
                assert!(align_of::<PhaseHandoffInformationTable>() <= 8);
                assert!(align_of::<GuidHob>() <= 8);
            }
            let mut buf = Self { bytes: [0; 256], len: 0 };
            let handoff = PhaseHandoffInformationTable {
                header: HobHeader {
                    r#type: HANDOFF,
                    length: size_of::<PhaseHandoffInformationTable>() as u16,
                    reserved: 0,
                },
                version: 0x0001_0000,
                boot_mode: BootMode::BootWithFullConfiguration,
                memory_top: 0x1000_0000,
                memory_bottom: 0x0010_0000,
                free_memory_top: 0x1000_0000,
                free_memory_bottom: 0x0020_0000,
                end_of_hob_list: 0,
            };
            buf.push_bytes(as_bytes(&handoff));
            buf
        }

        fn push_guid_hob(&mut self, guid: BinaryGuid, payload: &[u8]) {
            // HobIter::next() advances directly by `header.length`, so the recorded length must be 8-byte aligned.
            let total_len = (size_of::<GuidHob>() + payload.len() + 7) & !7;
            let hob = GuidHob {
                header: HobHeader { r#type: GUID_EXTENSION, length: total_len as u16, reserved: 0 },
                name: guid,
            };
            self.push_bytes(as_bytes(&hob));
            self.push_bytes(payload);
            self.align_to_8();
        }

        fn finish(&mut self) -> *const c_void {
            let end = HobHeader { r#type: END_OF_HOB_LIST, length: size_of::<HobHeader>() as u16, reserved: 0 };
            self.push_bytes(as_bytes(&end));
            self.bytes.as_ptr().cast()
        }

        fn push_bytes(&mut self, data: &[u8]) {
            self.bytes[self.len..self.len + data.len()].copy_from_slice(data);
            self.len += data.len();
        }

        fn align_to_8(&mut self) {
            self.len = (self.len + 7) & !7;
        }
    }

    fn as_bytes<T: Sized>(value: &T) -> &[u8] {
        // SAFETY: `value` is a valid, initialized stack value of size `size_of::<T>()`.
        unsafe { core::slice::from_raw_parts((value as *const T).cast::<u8>(), size_of::<T>()) }
    }

    fn config_bytes(major: u32, minor: u32) -> [u8; size_of::<MsvmPatinaConfig>()] {
        let config = MsvmPatinaConfig {
            version: MsvmPatinaConfigVersion { version_major: major, version_minor: minor },
            #[cfg(target_arch = "aarch64")]
            gic_distributor_base: 0x1000_0000,
            #[cfg(target_arch = "aarch64")]
            gic_redistributor_base: 0x2000_0000,
        };
        let mut out = [0u8; size_of::<MsvmPatinaConfig>()];
        out.copy_from_slice(as_bytes(&config));
        out
    }

    #[test]
    fn test_from_hob_list_finds_valid_config_after_other_hobs() {
        let mut hobs = TestHobBuffer::new();
        hobs.push_guid_hob(OTHER_HOB_GUID, &[1, 2, 3, 4]);
        hobs.push_guid_hob(
            MSVM_PATINA_CONFIG_HOB_GUID,
            &config_bytes(MSVM_PATINA_CONFIG_HOB_VERSION_MAJOR, MSVM_PATINA_CONFIG_HOB_VERSION_MINOR),
        );
        let ptr = hobs.finish();

        // SAFETY: `ptr` points to a valid stack-allocated HOB list for the duration of this call.
        let config = unsafe { MsvmPatinaConfig::from_hob_list(ptr) }.unwrap();
        // Copy packed fields to locals before asserting to avoid unaligned references.
        let major = config.version.version_major;
        let minor = config.version.version_minor;
        assert_eq!(major, MSVM_PATINA_CONFIG_HOB_VERSION_MAJOR);
        assert_eq!(minor, MSVM_PATINA_CONFIG_HOB_VERSION_MINOR);
        #[cfg(target_arch = "aarch64")]
        {
            let gicd = config.gic_distributor_base;
            let gicr = config.gic_redistributor_base;
            assert_eq!(gicd, 0x1000_0000);
            assert_eq!(gicr, 0x2000_0000);
        }
    }

    #[test]
    fn test_from_hob_list_accepts_higher_minor_version_with_trailing_bytes() {
        let mut payload = [0u8; size_of::<MsvmPatinaConfig>() + 8];
        payload[..size_of::<MsvmPatinaConfig>()].copy_from_slice(&config_bytes(
            MSVM_PATINA_CONFIG_HOB_VERSION_MAJOR,
            MSVM_PATINA_CONFIG_HOB_VERSION_MINOR + 5,
        ));
        payload[size_of::<MsvmPatinaConfig>()..].fill(0xAA);

        let mut hobs = TestHobBuffer::new();
        hobs.push_guid_hob(MSVM_PATINA_CONFIG_HOB_GUID, &payload);
        let ptr = hobs.finish();

        // SAFETY: `ptr` points to a valid stack-allocated HOB list for the duration of this call.
        let config = unsafe { MsvmPatinaConfig::from_hob_list(ptr) }.unwrap();
        // Copy packed fields to locals before asserting to avoid unaligned references.
        let major = config.version.version_major;
        let minor = config.version.version_minor;
        assert_eq!(major, MSVM_PATINA_CONFIG_HOB_VERSION_MAJOR);
        assert_eq!(minor, MSVM_PATINA_CONFIG_HOB_VERSION_MINOR + 5);
    }

    #[test]
    fn test_from_hob_list_rejects_major_version_mismatch() {
        let mut hobs = TestHobBuffer::new();
        hobs.push_guid_hob(
            MSVM_PATINA_CONFIG_HOB_GUID,
            &config_bytes(MSVM_PATINA_CONFIG_HOB_VERSION_MAJOR + 1, MSVM_PATINA_CONFIG_HOB_VERSION_MINOR),
        );
        let ptr = hobs.finish();

        // SAFETY: `ptr` points to a valid stack-allocated HOB list for the duration of this call.
        assert_eq!(unsafe { MsvmPatinaConfig::from_hob_list(ptr) }.unwrap_err(), EfiError::InvalidParameter);
    }

    #[test]
    fn test_from_hob_list_rejects_truncated_payload() {
        // Empty payload is smaller than MsvmPatinaConfigVersion (while keeping 8-byte HOB alignment).
        let mut hobs = TestHobBuffer::new();
        hobs.push_guid_hob(MSVM_PATINA_CONFIG_HOB_GUID, &[]);
        let ptr = hobs.finish();
        // SAFETY: `ptr` points to a valid stack-allocated HOB list for the duration of this call.
        assert_eq!(unsafe { MsvmPatinaConfig::from_hob_list(ptr) }.unwrap_err(), EfiError::InvalidParameter);

        // Payload has valid version prefix, but is smaller than MsvmPatinaConfig (when config > version).
        let version_only = MsvmPatinaConfigVersion {
            version_major: MSVM_PATINA_CONFIG_HOB_VERSION_MAJOR,
            version_minor: MSVM_PATINA_CONFIG_HOB_VERSION_MINOR,
        };
        // `MsvmPatinaConfig` only has extra fields beyond `MsvmPatinaConfigVersion` on AArch64.
        if size_of::<MsvmPatinaConfig>() > size_of::<MsvmPatinaConfigVersion>() {
            let mut hobs = TestHobBuffer::new();
            hobs.push_guid_hob(MSVM_PATINA_CONFIG_HOB_GUID, as_bytes(&version_only));
            let ptr = hobs.finish();
            // SAFETY: `ptr` points to a valid stack-allocated HOB list for the duration of this call.
            assert_eq!(unsafe { MsvmPatinaConfig::from_hob_list(ptr) }.unwrap_err(), EfiError::InvalidParameter);
        }
    }

    #[test]
    fn test_from_hob_list_returns_not_found_when_absent() {
        let mut hobs = TestHobBuffer::new();
        hobs.push_guid_hob(OTHER_HOB_GUID, &[1, 2, 3, 4]);
        let ptr = hobs.finish();

        // SAFETY: `ptr` points to a valid stack-allocated HOB list for the duration of this call.
        assert_eq!(unsafe { MsvmPatinaConfig::from_hob_list(ptr) }.unwrap_err(), EfiError::NotFound);
    }

    // `from_hob_list` uses `debug_assert!(!hob_list.is_null())`; the runtime `InvalidParameter` fallback
    // is only reachable when debug assertions are disabled (matching `[profile.test]` in `.cargo/config.toml`).
    #[cfg(not(debug_assertions))]
    #[test]
    fn test_from_hob_list_rejects_null_pointer() {
        // SAFETY: Testing the runtime null-pointer guard when debug assertions are disabled.
        assert_eq!(
            unsafe { MsvmPatinaConfig::from_hob_list(core::ptr::null()) }.unwrap_err(),
            EfiError::InvalidParameter
        );
    }
}
