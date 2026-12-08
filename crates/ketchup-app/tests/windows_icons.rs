//! The icons inside Ketchup.exe (Peťo Brieda, point 17: a `.ketchup` file needs
//! its own icon, not the program's). The installer names the document icon as
//! `Ketchup.exe,-2`, the icon group with resource number 2.
#![cfg(windows)]

const RT_ICON: u32 = 3;
const RT_GROUP_ICON: u32 = 14;
const SUBDIRECTORY: u32 = 0x8000_0000;

fn u16_at(bytes: &[u8], at: usize) -> usize {
    usize::from(u16::from_le_bytes([bytes[at], bytes[at + 1]]))
}

fn u32_at(bytes: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]])
}

fn usize_at(bytes: &[u8], at: usize) -> usize {
    usize::try_from(u32_at(bytes, at)).unwrap()
}

/// The resource section of a PE file and the address it is loaded at.
struct Resources<'a> {
    section: &'a [u8],
    address: usize,
}

impl<'a> Resources<'a> {
    fn of(exe: &'a [u8]) -> Self {
        let pe = usize_at(exe, 0x3C);
        assert_eq!(&exe[pe..pe + 4], b"PE\0\0", "not a PE file");
        let sections = u16_at(exe, pe + 6);
        let optional = pe + 24;
        assert_eq!(u16_at(exe, optional), 0x20B, "not a 64-bit PE file");
        let address = usize_at(exe, optional + 112 + 2 * 8);
        let table = optional + u16_at(exe, pe + 20);
        (0..sections)
            .map(|index| table + 40 * index)
            .find(|&section| usize_at(exe, section + 12) == address)
            .map(|section| {
                let start = usize_at(exe, section + 20);
                Self {
                    section: &exe[start..start + usize_at(exe, section + 16)],
                    address,
                }
            })
            .expect("Ketchup.exe has no resource section")
    }

    /// The (number, offset) of every entry of the directory at `offset`.
    fn entries(&self, offset: usize) -> Vec<(u32, u32)> {
        let count = u16_at(self.section, offset + 12) + u16_at(self.section, offset + 14);
        (0..count)
            .map(|index| offset + 16 + 8 * index)
            .map(|entry| (u32_at(self.section, entry), u32_at(self.section, entry + 4)))
            .collect()
    }

    fn subdirectory(&self, offset: usize, number: u32) -> Option<usize> {
        self.entries(offset)
            .into_iter()
            .find(|&(id, _)| id == number)
            .map(|(_, child)| usize::try_from(child & !SUBDIRECTORY).unwrap())
    }

    /// The data of resource `kind` number `name`, in its first language.
    fn data(&self, kind: u32, name: u32) -> Option<&'a [u8]> {
        let names = self.subdirectory(0, kind)?;
        let languages = self.subdirectory(names, name)?;
        let (_, leaf) = *self.entries(languages).first()?;
        let leaf = usize::try_from(leaf).unwrap();
        let start = usize_at(self.section, leaf) - self.address;
        Some(&self.section[start..start + usize_at(self.section, leaf + 4)])
    }
}

/// The images of an `.ico` file, in order.
fn ico_images(ico: &[u8]) -> Vec<&[u8]> {
    (0..u16_at(ico, 4))
        .map(|index| 6 + 16 * index)
        .map(|entry| {
            let start = usize_at(ico, entry + 12);
            &ico[start..start + usize_at(ico, entry + 8)]
        })
        .collect()
}

/// The images an icon group of the executable lists, in order.
fn group_images<'a>(resources: &Resources<'a>, group: u32) -> Vec<&'a [u8]> {
    let directory = resources
        .data(RT_GROUP_ICON, group)
        .unwrap_or_else(|| panic!("Ketchup.exe has no icon group {group}"));
    (0..u16_at(directory, 4))
        .map(|index| 6 + 14 * index + 12)
        .map(|at| u32::try_from(u16_at(directory, at)).unwrap())
        .map(|image| {
            resources
                .data(RT_ICON, image)
                .expect("listed image is missing")
        })
        .collect()
}

#[test]
fn ketchup_exe_carries_its_own_icon_and_the_document_icon() {
    let exe = std::fs::read(env!("CARGO_BIN_EXE_ketchup-app")).unwrap();
    let resources = Resources::of(&exe);
    let assets = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("assets");
    let program = std::fs::read(assets.join("ketchup.ico")).unwrap();
    let document = std::fs::read(assets.join("ketchup-document.ico")).unwrap();
    assert_eq!(group_images(&resources, 1), ico_images(&program));
    assert_eq!(group_images(&resources, 2), ico_images(&document));
    assert_ne!(ico_images(&program), ico_images(&document));
}
