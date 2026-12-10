pub const FS_MAGIC: &[u8; 4] = b"PFS3";
pub const ENC_MAGIC: &[u8; 4] = b"EFS1";
pub const DEFAULT_PATH: &str = "part.fs";

pub const BLOCK_SIZE: usize = 512;
pub const INODE_SIZE: usize = 128;
pub const INODES_PER_BLOCK: usize = BLOCK_SIZE / INODE_SIZE;
pub const DIRECT_BLOCKS: usize = 10;
pub const MAX_NAME: usize = 54;
pub const NULL_BLOCK: u32 = u32::MAX;
pub const INITIAL_INODES: u32 = 64;

pub const SB_BLOCK: u32 = 0;
pub const INODE_BMP_BLOCK: u32 = 1;
pub const DATA_BMP_BLOCK: u32 = 2;
pub const INODE_TABLE_START: u32 = 3;
