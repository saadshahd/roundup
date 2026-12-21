pub fn run_in_background() -> std::io::Result<()> {
    // SAFETY: changes only the calling thread; the class is libc's own and the relative priority
    // is 0, which every class accepts.
    match unsafe { libc::pthread_set_qos_class_self_np(libc::qos_class_t::QOS_CLASS_BACKGROUND, 0) }
    {
        0 => Ok(()),
        code => Err(std::io::Error::from_raw_os_error(code)),
    }
}
