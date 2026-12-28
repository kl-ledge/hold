//! hold-s3.exe, Hold's S3 component (the owner's choice, 2026-12-27): the AWS SDK and the S3
//! sessions ([`s3::S3`]) in a program of their own, which the installer adds when « Connexions
//! S3 » is ticked, so that hold.exe never carries them. hold.exe starts it and speaks to it on
//! its stdin and stdout ([`hold_remote::companion`]).

mod https;
pub mod s3;
