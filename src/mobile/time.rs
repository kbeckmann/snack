//! Days in the phone's time zone. chrono finds the zone through files that
//! iOS and Android do not have; the C library knows it everywhere.

/// The year and the day of the year at `ms` since 1970.
#[cfg(unix)]
pub fn local_day(ms: i64) -> (i32, i32) {
    let seconds = ms.div_euclid(1000) as libc::time_t;
    let mut parts = std::mem::MaybeUninit::<libc::tm>::zeroed();
    // SAFETY: both pointers are valid for the call, and a zeroed `tm` is valid.
    let parts = unsafe {
        libc::localtime_r(&seconds, parts.as_mut_ptr());
        parts.assume_init()
    };
    (parts.tm_year + 1900, parts.tm_yday)
}

#[cfg(not(unix))]
pub fn local_day(ms: i64) -> (i32, i32) { (1970, ms.div_euclid(24 * 60 * 60 * 1000) as i32) }

/// Reads the time zone again after the phone changed it.
pub fn zone_changed() {
    #[cfg(unix)]
    {
        unsafe extern "C" { fn tzset(); }
        // SAFETY: takes no arguments. The C library locks its own zone data.
        unsafe { tzset(); }
    }
}
