//! DXE Core X64 Binary for MsvmPkg
//!
//! ## License
//!
//! Copyright (c) Microsoft Corporation.
//!
//! SPDX-License-Identifier: Apache-2.0
//!
#![cfg(all(target_os = "uefi", feature = "x64"))]
#![no_std]
#![no_main]

use core::ffi::c_void;
use core::panic::PanicInfo;
use core::sync::atomic::AtomicU64;
use core::sync::atomic::Ordering;
use msvm_resources::FailFast;
use msvm_resources::config::MsvmPatinaConfig;
use msvm_resources::x64::COM2_REGISTER_BASE;
use patina::{debug::log::Format, peripheral::serial::uart::Uart16550, standard::efi};
use patina_adv_logger::{
    component::AdvancedLoggerComponent,
    logger::{AdvancedLogger, TargetFilter},
};
use patina_dxe_core::*;
use patina_ffs_extractors::CompositeSectionExtractor;
use patina_stacktrace::StackTrace;
extern crate alloc;

#[panic_handler]
fn panic(info: &PanicInfo) -> ! {
    log::error!("{}", info);

    if let Err(err) = unsafe { StackTrace::dump() } {
        log::error!("StackTrace: {}", err);
    }

    patina_debugger::breakpoint();

    msvm_resources::x64::MsvmFailFast::fail_fast(efi::Status::ABORTED.as_usize(), 0, 0, 0, 0)
}

static LOGGER: AdvancedLogger<Uart16550> = AdvancedLogger::new(
    Format::Standard,
    &[
        TargetFilter { target: "goblin", log_level: log::LevelFilter::Off, hw_filter_override: None },
        TargetFilter { target: "gcd_measure", log_level: log::LevelFilter::Off, hw_filter_override: None },
        TargetFilter { target: "allocations", log_level: log::LevelFilter::Off, hw_filter_override: None },
        TargetFilter { target: "efi_memory_map", log_level: log::LevelFilter::Off, hw_filter_override: None },
    ],
    log::LevelFilter::Info,
    // SAFETY: This is the IO port for MSVM X64 serial traffic
    unsafe { Uart16550::new_io(COM2_REGISTER_BASE) },
);

#[cfg(feature = "enable_debugger")]
const _ENABLE_DEBUGGER: bool = true;
#[cfg(not(feature = "enable_debugger"))]
const _ENABLE_DEBUGGER: bool = false;

#[cfg(feature = "build_debugger")]
static DEBUGGER: patina_debugger::PatinaDebugger<Uart16550> =
    // SAFETY: This is the IO port base address for the MSVM X64 debugger
    patina_debugger::PatinaDebugger::new(unsafe { Uart16550::new_io(msvm_resources::x64::COM1_REGISTER_BASE) })
            .with_force_enable(_ENABLE_DEBUGGER)
            .with_log_policy(patina_debugger::DebuggerLoggingPolicy::FullLogging)
            .with_transport_init();

static TSC_FREQUENCY: AtomicU64 = AtomicU64::new(0);

struct Msvm;

// Default `MemoryInfo` implementation is sufficient for Msvm.
impl MemoryInfo for Msvm {}

impl CpuInfo for Msvm {
    const ENABLE_MP_SERVICES: bool = false;

    fn perf_timer_frequency() -> Option<u64> {
        match TSC_FREQUENCY.load(Ordering::Acquire) {
            0 => None,
            frequency => Some(frequency),
        }
    }

    fn exception_handlers() -> &'static [(ExceptionType, &'static dyn InterruptHandler)] {
        msvm_resources::x64::exception_handlers()
    }
}

impl ComponentInfo for Msvm {
    fn configs(_add: Add<Config>) {}

    fn components(mut add: Add<Component>) {
        add.component(AdvancedLoggerComponent::<Uart16550>::new(&LOGGER));
    }
}

impl PlatformInfo for Msvm {
    type CpuInfo = Self;
    type MemoryInfo = Self;
    type ComponentInfo = Self;
    type Extractor = CompositeSectionExtractor;

    const UEFI_SPEC_VERSION: patina::UefiSpecVersion = patina::UefiSpecVersion::V2_7;
}

static CORE: Core<Msvm> = Core::new(CompositeSectionExtractor::new());

#[cfg_attr(target_os = "uefi", unsafe(export_name = "efi_main"))]
/// # Safety
/// We must take on faith that the physical_hob_list pointer is valid.
pub unsafe extern "efiapi" fn _start(physical_hob_list: *const c_void) -> ! {
    log::set_logger(&LOGGER).map(|()| log::set_max_level(log::LevelFilter::Trace)).unwrap();
    // SAFETY: The physical_hob_list pointer is considered valid at this point as it's provided by the previous
    // FW stage.
    unsafe {
        LOGGER.init(physical_hob_list).unwrap();
    }

    #[cfg(feature = "build_debugger")]
    patina_debugger::set_debugger(&DEBUGGER);

    if let Ok(config) = unsafe { MsvmPatinaConfig::from_hob_list(physical_hob_list) } {
        TSC_FREQUENCY.store(config.tsc_frequency, Ordering::Release);
    } else {
        log::warn!("TSC frequency unavailable in MSVM config HOB; using timer calibration");
    }

    log::info!("DXE Core Platform Binary v{}", env!("CARGO_PKG_VERSION"));
    CORE.entry_point(physical_hob_list)
}
