//! Ask the Shell to build its own file-item data using the same spelling
//! of the path as CF_HDROP. A plain parse expands short parent names.
use std::{cell::Cell, path::Path};
use windows::{
    Win32::{
        Foundation::E_POINTER,
        Storage::FileSystem::{FindClose, FindFirstFileW, WIN32_FIND_DATAW},
        System::Com::{CreateBindCtx, FORMATETC, IDataObject, STGMEDIUM},
        UI::Shell::{
            BHID_DataObject, IFileSystemBindData, IFileSystemBindData_Impl, IShellItem,
            SHCreateItemFromParsingName, STR_FILE_SYS_BIND_DATA,
        },
    },
    core::{HSTRING, Result, implement},
};

#[implement(IFileSystemBindData)]
struct FileData(Cell<WIN32_FIND_DATAW>);

impl IFileSystemBindData_Impl for FileData_Impl {
    fn SetFindData(&self, data: *const WIN32_FIND_DATAW) -> Result<()> {
        let Some(info) = (unsafe { data.as_ref() }) else {
            return Err(E_POINTER.into());
        };
        self.0.set(*info);
        Ok(())
    }
    fn GetFindData(&self, data: *mut WIN32_FIND_DATAW) -> Result<()> {
        if data.is_null() {
            return Err(E_POINTER.into());
        }
        unsafe { data.write(self.0.get()) };
        Ok(())
    }
}

/// The Shell constructs the CIDA and transfers its medium to the caller.
/// Pass the actual find data so the Shell keeps even an 8.3 parent path.
pub(super) fn id_list(path: &Path, format: &FORMATETC) -> Result<STGMEDIUM> {
    let name = HSTRING::from(path);
    unsafe {
        let mut info = WIN32_FIND_DATAW::default();
        let find = FindFirstFileW(&name, &mut info)?;
        FindClose(find)?;
        let metadata: IFileSystemBindData = FileData(Cell::new(info)).into();
        let bind = CreateBindCtx(0)?;
        bind.RegisterObjectParam(STR_FILE_SYS_BIND_DATA, &metadata)?;
        let item: IShellItem = SHCreateItemFromParsingName(&name, &bind)?;
        let shell: IDataObject = item.BindToHandler(None, &BHID_DataObject)?;
        shell.GetData(format)
    }
}
