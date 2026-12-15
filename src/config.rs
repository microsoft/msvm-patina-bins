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
const MSVM_PATINA_CONFIG_HOB_VERSION_MINOR: u32 = 1;

/// This must match the configuration structure in mu_msvm
/// #pragma pack(push, 1)
/// typedef struct _MSVM_PATINA_CONFIG {
///   UINT32                  VersionMajor;
///   UINT32                  VersionMinor;
/// #if defined (MDE_CPU_AARCH64)
///   EFI_PHYSICAL_ADDRESS    GicDistributorBase;
///   EFI_PHYSICAL_ADDRESS    GicRedistributorBase;
/// #endif
/// #if defined (MDE_CPU_X64)
///   UINT64                  TscFrequency;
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
    /// Raw TSC frequency in Hz (X64 only).
    #[cfg(target_arch = "x86_64")]
    pub tsc_frequency: u64,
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
    fn from_bytes(data: &[u8]) -> Result<Self, EfiError> {
        let (version, _) =
            Ref::<_, MsvmPatinaConfigVersion>::from_prefix(data).map_err(|_| EfiError::InvalidParameter)?;
        if version.version_major != MSVM_PATINA_CONFIG_HOB_VERSION_MAJOR
            || (cfg!(target_arch = "x86_64") && version.version_minor < MSVM_PATINA_CONFIG_HOB_VERSION_MINOR)
        {
            return Err(EfiError::InvalidParameter);
        }

        let (config, _) = Ref::<_, Self>::from_prefix(data).map_err(|_| EfiError::InvalidParameter)?;
        #[cfg(target_arch = "x86_64")]
        if config.tsc_frequency == 0 {
            return Err(EfiError::InvalidParameter);
        }

        Ok(*config)
    }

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
                return Self::from_bytes(data);
            }
        }

        Err(EfiError::NotFound)
    }
}
