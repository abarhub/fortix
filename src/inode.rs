use crate::consts::*;

// Layout (128 bytes):
//   0:       in_use (u8)
//   1:       name_len (u8)
//   2..56:   name (54 bytes max)
//   56..60:  size (u32)
//   60..68:  created (u64)
//   68..76:  modified (u64)
//   76..116: direct[10] (10 × u32)
//   116..120: indirect (u32)
//   120..128: padding

pub struct Inode {
    pub in_use: bool,
    pub name: String,
    pub size: u32,
    pub created: u64,
    pub modified: u64,
    pub direct: [u32; DIRECT_BLOCKS],
    pub indirect: u32,
}

impl Inode {
    pub fn empty() -> Self {
        Inode {
            in_use: false,
            name: String::new(),
            size: 0,
            created: 0,
            modified: 0,
            direct: [NULL_BLOCK; DIRECT_BLOCKS],
            indirect: NULL_BLOCK,
        }
    }

    pub fn from_bytes(data: &[u8]) -> Self {
        let in_use = data[0] != 0;
        let name_len = (data[1] as usize).min(MAX_NAME);
        let name = String::from_utf8_lossy(&data[2..2 + name_len]).to_string();
        let size = u32::from_le_bytes(data[56..60].try_into().unwrap());
        let created = u64::from_le_bytes(data[60..68].try_into().unwrap());
        let modified = u64::from_le_bytes(data[68..76].try_into().unwrap());
        let mut direct = [NULL_BLOCK; DIRECT_BLOCKS];
        for i in 0..DIRECT_BLOCKS {
            let off = 76 + i * 4;
            direct[i] = u32::from_le_bytes(data[off..off + 4].try_into().unwrap());
        }
        let indirect = u32::from_le_bytes(data[116..120].try_into().unwrap());
        Inode { in_use, name, size, created, modified, direct, indirect }
    }

    pub fn to_bytes(&self) -> [u8; INODE_SIZE] {
        let mut b = [0u8; INODE_SIZE];
        b[0] = u8::from(self.in_use);
        let name_bytes = self.name.as_bytes();
        let len = name_bytes.len().min(MAX_NAME);
        b[1] = len as u8;
        b[2..2 + len].copy_from_slice(&name_bytes[..len]);
        b[56..60].copy_from_slice(&self.size.to_le_bytes());
        b[60..68].copy_from_slice(&self.created.to_le_bytes());
        b[68..76].copy_from_slice(&self.modified.to_le_bytes());
        for i in 0..DIRECT_BLOCKS {
            let off = 76 + i * 4;
            b[off..off + 4].copy_from_slice(&self.direct[i].to_le_bytes());
        }
        b[116..120].copy_from_slice(&self.indirect.to_le_bytes());
        b
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_empty_inode_roundtrip() {
        let inode = Inode::empty();
        let bytes = inode.to_bytes();
        let restored = Inode::from_bytes(&bytes);
        assert!(!restored.in_use);
        assert_eq!(restored.name, "");
        assert_eq!(restored.size, 0);
        assert_eq!(restored.direct, [NULL_BLOCK; DIRECT_BLOCKS]);
        assert_eq!(restored.indirect, NULL_BLOCK);
    }

    #[test]
    fn test_inode_roundtrip_with_data() {
        let inode = Inode {
            in_use: true,
            name: "/dir/test.txt".to_string(),
            size: 1234,
            created: 1000,
            modified: 2000,
            direct: {
                let mut d = [NULL_BLOCK; DIRECT_BLOCKS];
                d[0] = 42;
                d[1] = 43;
                d
            },
            indirect: 99,
        };
        let bytes = inode.to_bytes();
        assert_eq!(bytes.len(), INODE_SIZE);

        let restored = Inode::from_bytes(&bytes);
        assert!(restored.in_use);
        assert_eq!(restored.name, "/dir/test.txt");
        assert_eq!(restored.size, 1234);
        assert_eq!(restored.created, 1000);
        assert_eq!(restored.modified, 2000);
        assert_eq!(restored.direct[0], 42);
        assert_eq!(restored.direct[1], 43);
        assert_eq!(restored.direct[2], NULL_BLOCK);
        assert_eq!(restored.indirect, 99);
    }

    #[test]
    fn test_inode_name_truncation() {
        let long_name = "a".repeat(100);
        let inode = Inode {
            in_use: true,
            name: long_name,
            size: 0,
            created: 0,
            modified: 0,
            direct: [NULL_BLOCK; DIRECT_BLOCKS],
            indirect: NULL_BLOCK,
        };
        let bytes = inode.to_bytes();
        let restored = Inode::from_bytes(&bytes);
        assert_eq!(restored.name.len(), MAX_NAME);
    }
}
