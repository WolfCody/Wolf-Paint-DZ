//! Bounded, chunked byte streaming used by Android file export.
//!
//! The helper is platform-independent so its length/limit/failure behaviour can
//! be exercised by host tests; Android MediaStore remains the platform sink.

use std::io::{self, Read};

pub(crate) const STREAM_CHUNK_BYTES: usize = 64 * 1024;

#[derive(Debug)]
pub(crate) enum BoundedCopyError<E> {
    Io(io::Error),
    LimitExceeded {
        expected_bytes: u64,
        max_bytes: u64,
    },
    LengthMismatch {
        expected_bytes: u64,
        actual_bytes: u64,
    },
    Sink(E),
    Allocation(String),
}

/// Copies exactly the declared source length in bounded chunks.
///
/// A source that is shorter or longer than its metadata snapshot is rejected.
/// A sink error stops the copy immediately; callers must discard any partial
/// destination (MediaStore exports keep their row pending until this returns).
pub(crate) fn copy_bounded<R, F, E>(
    source: &mut R,
    expected_bytes: u64,
    max_bytes: u64,
    write_chunk: F,
) -> Result<(), BoundedCopyError<E>>
where
    R: Read,
    F: FnMut(&[u8]) -> Result<(), E>,
{
    copy_bounded_with_chunk_bytes(
        source,
        expected_bytes,
        max_bytes,
        STREAM_CHUNK_BYTES,
        write_chunk,
    )
}

fn copy_bounded_with_chunk_bytes<R, F, E>(
    source: &mut R,
    expected_bytes: u64,
    max_bytes: u64,
    chunk_bytes: usize,
    mut write_chunk: F,
) -> Result<(), BoundedCopyError<E>>
where
    R: Read,
    F: FnMut(&[u8]) -> Result<(), E>,
{
    if expected_bytes > max_bytes {
        return Err(BoundedCopyError::LimitExceeded {
            expected_bytes,
            max_bytes,
        });
    }

    let mut buffer = Vec::new();
    buffer
        .try_reserve_exact(chunk_bytes)
        .map_err(|error| BoundedCopyError::Allocation(error.to_string()))?;
    buffer.resize(chunk_bytes, 0);

    let mut written = 0_u64;
    loop {
        let count = loop {
            match source.read(&mut buffer) {
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                result => break result.map_err(BoundedCopyError::Io)?,
            }
        };
        if count == 0 {
            break;
        }

        let next_written =
            written
                .checked_add(count as u64)
                .ok_or(BoundedCopyError::LengthMismatch {
                    expected_bytes,
                    actual_bytes: u64::MAX,
                })?;
        if next_written > expected_bytes {
            return Err(BoundedCopyError::LengthMismatch {
                expected_bytes,
                actual_bytes: next_written,
            });
        }
        if next_written > max_bytes {
            return Err(BoundedCopyError::LimitExceeded {
                expected_bytes: next_written,
                max_bytes,
            });
        }

        write_chunk(&buffer[..count]).map_err(BoundedCopyError::Sink)?;
        written = next_written;
    }

    if written != expected_bytes {
        return Err(BoundedCopyError::LengthMismatch {
            expected_bytes,
            actual_bytes: written,
        });
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use std::io::{self, Cursor, Read};

    use super::{BoundedCopyError, STREAM_CHUNK_BYTES, copy_bounded};

    #[test]
    fn copies_exact_length_in_fixed_size_chunks() {
        let source = (0..(STREAM_CHUNK_BYTES * 2 + 7))
            .map(|index| (index % 251) as u8)
            .collect::<Vec<_>>();
        let mut cursor = Cursor::new(source.clone());
        let mut copied = Vec::new();
        let mut chunk_sizes = Vec::new();

        copy_bounded(
            &mut cursor,
            source.len() as u64,
            source.len() as u64,
            |chunk| {
                chunk_sizes.push(chunk.len());
                copied.extend_from_slice(chunk);
                Ok::<(), &'static str>(())
            },
        )
        .unwrap();

        assert_eq!(chunk_sizes, vec![STREAM_CHUNK_BYTES, STREAM_CHUNK_BYTES, 7]);
        assert_eq!(copied, source);
    }

    #[test]
    fn rejects_declared_size_over_limit_before_writing_any_bytes() {
        let mut cursor = Cursor::new(vec![7_u8; 32]);
        let mut wrote_anything = false;

        let result = copy_bounded(&mut cursor, 32, 31, |_| {
            wrote_anything = true;
            Ok::<(), &'static str>(())
        });

        assert!(matches!(
            result,
            Err(BoundedCopyError::LimitExceeded {
                expected_bytes: 32,
                max_bytes: 31
            })
        ));
        assert!(!wrote_anything);
    }

    #[test]
    fn rejects_a_truncated_source_after_reporting_only_partial_output() {
        let source = vec![0x5a_u8; 12];
        let mut cursor = Cursor::new(source.clone());
        let mut partial_output = Vec::new();

        let result = copy_bounded(&mut cursor, 20, 32, |chunk| {
            partial_output.extend_from_slice(chunk);
            Ok::<(), &'static str>(())
        });

        assert!(matches!(
            result,
            Err(BoundedCopyError::LengthMismatch {
                expected_bytes: 20,
                actual_bytes: 12
            })
        ));
        assert_eq!(partial_output, source);
    }

    #[test]
    fn rejects_a_source_that_grows_beyond_its_metadata_snapshot() {
        let mut cursor = Cursor::new(vec![0x33_u8; 16]);
        let mut partial_output = Vec::new();

        let result = copy_bounded(&mut cursor, 8, 32, |chunk| {
            partial_output.extend_from_slice(chunk);
            Ok::<(), &'static str>(())
        });

        assert!(matches!(
            result,
            Err(BoundedCopyError::LengthMismatch {
                expected_bytes: 8,
                actual_bytes: 16
            })
        ));
        assert!(partial_output.is_empty());
    }

    #[test]
    fn stops_immediately_when_the_destination_rejects_a_chunk() {
        let mut cursor = Cursor::new(vec![0x44_u8; STREAM_CHUNK_BYTES + 10]);
        let mut writes = 0_usize;

        let result = copy_bounded(
            &mut cursor,
            (STREAM_CHUNK_BYTES + 10) as u64,
            (STREAM_CHUNK_BYTES + 10) as u64,
            |_| {
                writes += 1;
                Err("provider write failed")
            },
        );

        assert!(matches!(
            result,
            Err(BoundedCopyError::Sink("provider write failed"))
        ));
        assert_eq!(writes, 1);
        assert_eq!(cursor.position(), STREAM_CHUNK_BYTES as u64);
    }

    struct InterruptedOnce<R> {
        inner: R,
        interrupt_next: bool,
    }

    impl<R: Read> Read for InterruptedOnce<R> {
        fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
            if self.interrupt_next {
                self.interrupt_next = false;
                return Err(io::Error::from(io::ErrorKind::Interrupted));
            }
            self.inner.read(buffer)
        }
    }

    struct FailsRead;

    impl Read for FailsRead {
        fn read(&mut self, _buffer: &mut [u8]) -> io::Result<usize> {
            Err(io::Error::other("simulated staging-file read failure"))
        }
    }

    #[test]
    fn reports_source_read_failures_without_writing_a_chunk() {
        let mut source = FailsRead;
        let mut wrote_anything = false;

        let result = copy_bounded(&mut source, 1, 1, |_| {
            wrote_anything = true;
            Ok::<(), &'static str>(())
        });

        match result {
            Err(BoundedCopyError::Io(error)) => {
                assert_eq!(
                    error.to_string(),
                    "simulated staging-file read failure"
                );
            }
            other => panic!("expected source I/O failure, got {other:?}"),
        }
        assert!(!wrote_anything);
    }

    #[test]
    fn reports_fallible_chunk_buffer_allocation_errors() {
        let mut source = Cursor::new(Vec::<u8>::new());
        let result = copy_bounded_with_chunk_bytes(
            &mut source,
            0,
            0,
            usize::MAX,
            |_| Ok::<(), &'static str>(()),
        );

        match result {
            Err(BoundedCopyError::Allocation(message)) => {
                assert!(!message.is_empty());
            }
            other => panic!("expected allocation failure, got {other:?}"),
        }
    }

    struct FailingReader;

    impl Read for FailingReader {
        fn read(&mut self, _buffer: &mut [u8]) -> io::Result<usize> {
            Err(io::Error::new(
                io::ErrorKind::Other,
                "source read failed",
            ))
        }
    }

    #[test]
    fn preserves_source_read_errors() {
        let mut source = FailingReader;
        let result = copy_bounded(&mut source, 1, 1, |_| Ok::<(), &'static str>(()));

        assert!(matches!(
            result,
            Err(BoundedCopyError::Io(error))
                if error.kind() == io::ErrorKind::Other
                    && error.to_string() == "source read failed"
        ));
    }

    #[test]
    fn reports_bounded_buffer_allocation_failure() {
        let mut source = Cursor::new(Vec::<u8>::new());
        let result = super::copy_bounded_with_chunk_bytes(
            &mut source,
            0,
            0,
            usize::MAX,
            |_| Ok::<(), &'static str>(()),
        );

        assert!(matches!(
            result,
            Err(BoundedCopyError::Allocation(message)) if !message.is_empty()
        ));
    }

    #[test]
    fn retries_interrupted_source_reads_without_losing_bytes() {
        let data = vec![0xAB_u8; 128];
        let mut source = InterruptedOnce {
            inner: Cursor::new(data.clone()),
            interrupt_next: true,
        };
        let mut output = Vec::new();

        copy_bounded(&mut source, data.len() as u64, 256, |chunk| {
            output.extend_from_slice(chunk);
            Ok::<(), &'static str>(())
        })
        .unwrap();

        assert_eq!(output, data);
    }
}
