//! Small, CPU-only API 17 surface for the optional, per-user ONNX Runtime.
//! The worker owning these objects is the only thread that calls the DLL.
//! Fields are declared in drop order: values and sessions before the environment,
//! the environment before the module that owns all the release functions.
use super::models;
use anyhow::{Context, Result, ensure};
use ort_sys::*;
use sha2::{Digest, Sha256};
use std::{
    ffi::{CStr, CString, c_char},
    fs::OpenOptions,
    os::windows::fs::OpenOptionsExt,
    path::Path,
    ptr::{NonNull, null, null_mut},
    rc::Rc,
};
use windows::{
    Win32::{
        Foundation::{FreeLibrary, HMODULE},
        System::LibraryLoader::{GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW},
    },
    core::{HSTRING, s},
};

// Digests of onnxruntime/capi/onnxruntime.dll in the two pinned 1.32.0
// wheels. Verify the actual file before handing it to the Windows loader.
#[cfg(target_arch = "x86_64")]
const DLL_SHA: &str = "443c0065fcdba17618ddef05050308f4b471893c5c7da0337d6957c9073ad8a7";
#[cfg(target_arch = "aarch64")]
const DLL_SHA: &str = "a5c1951a7d495fa0c22a0865fe36981fe67f9d5dc7ba3893c20fa7266dd1e994";

struct Module(HMODULE);
impl Drop for Module {
    fn drop(&mut self) {
        unsafe {
            let _ = FreeLibrary(self.0);
        }
    }
}
struct Library {
    table: NonNull<OrtApi>,
    _module: Module,
}
impl Library {
    fn load(dir: &Path) -> Result<Self> {
        let path = dir.join(models::DLL).canonicalize()?;
        let mut file = OpenOptions::new().read(true).share_mode(1).open(&path)?;
        let mut hash = Sha256::new();
        std::io::copy(&mut file, &mut hash)?;
        ensure!(
            format!("{:x}", hash.finalize()) == DLL_SHA,
            "onnxruntime.dll 校验失败，请重新安装 PP-OCRv6"
        );
        // SAFETY: the digest pins the ABI, the open handle denies changes or
        // deletion while loading, and the library outlives all derived pointers.
        unsafe {
            let module = Module(
                LoadLibraryExW(
                    &HSTRING::from(path.as_os_str()),
                    None,
                    LOAD_LIBRARY_SEARCH_SYSTEM32,
                )
                .context("加载 onnxruntime.dll 失败")?,
            );
            let proc =
                GetProcAddress(module.0, s!("OrtGetApiBase")).context("未找到 OrtGetApiBase")?;
            let get: unsafe extern "system" fn() -> *const OrtApiBase = std::mem::transmute(proc);
            let base = get().as_ref().context("OrtGetApiBase 返回空指针")?;
            let table = NonNull::new((base.GetApi)(17).cast_mut())
                .context("ONNX Runtime 不支持 API 版本 17")?;
            Ok(Self {
                table,
                _module: module,
            })
        }
    }
    fn api(&self) -> &OrtApi {
        unsafe { self.table.as_ref() }
    }
    fn check(&self, status: OrtStatusPtr) -> Result<()> {
        if status.0.is_null() {
            return Ok(());
        }
        let api = self.api();
        unsafe {
            let s = (api.GetErrorMessage)(status.0);
            let msg = if s.is_null() {
                "ONNX Runtime 内部错误".into()
            } else {
                CStr::from_ptr(s).to_string_lossy().into_owned()
            };
            (api.ReleaseStatus)(status.0);
            anyhow::bail!("{msg}")
        }
    }
    fn object<T>(
        &self,
        release: Release<T>,
        build: impl FnOnce(*mut *mut T) -> OrtStatusPtr,
    ) -> Result<Owned<T>> {
        let mut ptr = null_mut();
        let status = build(&mut ptr);
        let owned = Owned(ptr, release);
        self.check(status)?;
        ensure!(!ptr.is_null(), "ONNX Runtime returned a null object");
        Ok(owned)
    }
}
type Release<T> = unsafe extern "system" fn(*mut T);
struct Owned<T>(*mut T, Release<T>);
impl<T> Drop for Owned<T> {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { (self.1)(self.0) }
        }
    }
}

pub(super) struct Runtime {
    allocator: *mut OrtAllocator,
    memory: Owned<OrtMemoryInfo>,
    env: Owned<OrtEnv>,
    lib: Library,
}
impl Runtime {
    pub fn load(dir: &Path) -> Result<Rc<Self>> {
        let lib = Library::load(dir)?;
        let api = lib.api();
        // SAFETY: API functions write to one correctly typed out parameter
        // each. The default allocator belongs to ORT and must not be released.
        unsafe {
            let env = lib.object(api.ReleaseEnv, |p| {
                (api.CreateEnv)(
                    OrtLoggingLevel::ORT_LOGGING_LEVEL_ERROR,
                    c"pinpix".as_ptr(),
                    p,
                )
            })?;
            let memory = lib.object(api.ReleaseMemoryInfo, |p| {
                (api.CreateCpuMemoryInfo)(
                    OrtAllocatorType::OrtArenaAllocator,
                    OrtMemType::OrtMemTypeDefault,
                    p,
                )
            })?;
            let mut allocator = null_mut();
            lib.check((api.GetAllocatorWithDefaultOptions)(&mut allocator))?;
            ensure!(!allocator.is_null(), "no ORT allocator");
            Ok(Rc::new(Self {
                allocator,
                memory,
                env,
                lib,
            }))
        }
    }
    fn string(&self, build: impl FnOnce(*mut *mut c_char) -> OrtStatusPtr) -> Result<CString> {
        let mut ptr = null_mut();
        self.lib.check(build(&mut ptr))?;
        ensure!(!ptr.is_null(), "ONNX Runtime returned an empty string");
        // ORT allocates all names and custom metadata using our allocator.
        unsafe {
            let copy = CStr::from_ptr(ptr).to_owned();
            self.lib
                .check((self.lib.api().AllocatorFree)(self.allocator, ptr.cast()))?;
            Ok(copy)
        }
    }
    pub fn session(self: &Rc<Self>, path: &Path) -> Result<Session> {
        let lib = &self.lib;
        let api = lib.api();
        let threads =
            (std::thread::available_parallelism().map_or(1, usize::from) / 2).clamp(1, 4) as i32;
        let model = HSTRING::from(path.as_os_str());
        // SAFETY: all borrowed options, names and path storage are retained
        // through session construction. ORT owns the returned session.
        unsafe {
            let opts = lib.object(api.ReleaseSessionOptions, |p| (api.CreateSessionOptions)(p))?;
            lib.check((api.SetIntraOpNumThreads)(opts.0, threads))?;
            lib.check((api.SetSessionGraphOptimizationLevel)(
                opts.0,
                GraphOptimizationLevel::ORT_ENABLE_ALL,
            ))?;
            lib.check((api.DisableCpuMemArena)(opts.0))?;
            let handle = lib.object(api.ReleaseSession, |p| {
                (api.CreateSession)(self.env.0, model.as_ptr(), opts.0, p)
            })?;
            let input =
                self.string(|p| (api.SessionGetInputName)(handle.0, 0, self.allocator, p))?;
            let output =
                self.string(|p| (api.SessionGetOutputName)(handle.0, 0, self.allocator, p))?;
            Ok(Session {
                handle,
                input,
                output,
                runtime: self.clone(),
            })
        }
    }
}
pub(super) struct Session {
    handle: Owned<OrtSession>,
    input: CString,
    output: CString,
    runtime: Rc<Runtime>,
}
const FLOAT: ONNXTensorElementDataType =
    ONNXTensorElementDataType::ONNX_TENSOR_ELEMENT_DATA_TYPE_FLOAT;
impl Session {
    pub fn dictionary(&self) -> Result<String> {
        let lib = &self.runtime.lib;
        let api = lib.api();
        unsafe {
            let meta = lib.object(api.ReleaseModelMetadata, |p| {
                (api.SessionGetModelMetadata)(self.handle.0, p)
            })?;
            Ok(self
                .runtime
                .string(|p| {
                    (api.ModelMetadataLookupCustomMetadataMap)(
                        meta.0,
                        self.runtime.allocator,
                        c"character".as_ptr(),
                        p,
                    )
                })?
                .into_string()?)
        }
    }
    /// The input aliases the caller's slice only for the synchronous Run.
    /// Check the returned element type before exposing data to the decoder.
    pub fn run<T>(
        &self,
        input: &mut [f32],
        shape: [usize; 4],
        decode: impl FnOnce(&[f32], &[usize]) -> Result<T>,
    ) -> Result<T> {
        ensure!(
            !input.is_empty()
                && shape.iter().copied().try_fold(1usize, usize::checked_mul) == Some(input.len()),
            "无效的推理输入张量"
        );
        let shape = shape.map(|d| d as i64);
        let lib = &self.runtime.lib;
        let api = lib.api();
        unsafe {
            let tensor = lib.object(api.ReleaseValue, |p| {
                (api.CreateTensorWithDataAsOrtValue)(
                    self.runtime.memory.0,
                    input.as_mut_ptr().cast(),
                    std::mem::size_of_val(input),
                    shape.as_ptr(),
                    4,
                    FLOAT,
                    p,
                )
            })?;
            let result = lib.object(api.ReleaseValue, |p| {
                (api.Run)(
                    self.handle.0,
                    null(),
                    &self.input.as_ptr(),
                    &tensor.0.cast_const(),
                    1,
                    &self.output.as_ptr(),
                    1,
                    p,
                )
            })?;
            let info = lib.object(api.ReleaseTensorTypeAndShapeInfo, |p| {
                (api.GetTensorTypeAndShape)(result.0, p)
            })?;
            let mut dtype = ONNXTensorElementDataType::ONNX_TENSOR_ELEMENT_DATA_TYPE_UNDEFINED;
            lib.check((api.GetTensorElementType)(info.0, &mut dtype))?;
            ensure!(dtype == FLOAT, "expected floating point output");
            let mut n = 0;
            lib.check((api.GetDimensionsCount)(info.0, &mut n))?;
            ensure!(n > 0 && n <= 8, "unexpected tensor rank");
            let mut raw = [0i64; 8];
            lib.check((api.GetDimensions)(info.0, raw.as_mut_ptr(), n))?;
            let mut dims = [0usize; 8];
            let dims = &mut dims[..n];
            for (d, value) in dims.iter_mut().zip(raw) {
                *d = usize::try_from(value)?;
            }
            let mut count = 0;
            lib.check((api.GetTensorShapeElementCount)(info.0, &mut count))?;
            ensure!(
                dims.iter().copied().try_fold(1usize, usize::checked_mul) == Some(count)
                    && count <= isize::MAX as usize / 4,
                "invalid output shape"
            );
            if count == 0 {
                return decode(&[], dims);
            }
            let mut ptr = null_mut();
            lib.check((api.GetTensorMutableData)(result.0, &mut ptr))?;
            ensure!(
                !ptr.is_null() && ptr.cast::<f32>().is_aligned(),
                "无法读取输出张量数据"
            );
            // The decoder cannot retain this slice beyond the callback.
            // The OrtValue and the DLL both stay alive until it returns.
            let data = std::slice::from_raw_parts(ptr.cast::<f32>(), count);
            decode(data, dims)
        }
    }
}

#[test]
fn reject_unverified_runtime() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join(models::DLL), [9; 1024]).unwrap();
    assert!(
        Runtime::load(dir.path())
            .err()
            .unwrap()
            .to_string()
            .contains("校验失败")
    );
}

#[cfg(feature = "ppocr-test")]
#[test]
fn actual_ort_types_dictionary_and_cleanup() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("target/ppocr-fixture/ocr");
    let loaded = || unsafe {
        windows::Win32::System::LibraryLoader::GetModuleHandleW(&HSTRING::from(
            dir.join(models::DLL).as_os_str(),
        ))
        .is_ok()
    };
    assert!(!loaded());
    {
        let rt = Runtime::load(&dir).unwrap();
        assert!(loaded());
        let det = rt.session(&dir.join(models::DET)).unwrap();
        let rec = rt.session(&dir.join(models::REC)).unwrap();
        assert!(rec.dictionary().unwrap().contains('中'));
        let layout = |data: &[f32], dims: &[usize]| Ok((data.len(), dims.to_vec()));
        assert!(det.run(&mut [], [1, 3, 1, 1], layout).is_err());
        assert!(rec.run(&mut [3.], [1, 3, 1, 1], layout).is_err());
        drop(rt);
        let (count, dims) = det
            .run(&mut vec![1.; 3 * 128 * 320], [1, 3, 128, 320], layout)
            .unwrap();
        assert_eq!(dims, [1, 1, 128, 320]);
        assert_eq!(count, 128 * 320);
        let (count, dims) = rec
            .run(&mut vec![1.; 3 * 48 * 320], [1, 3, 48, 320], layout)
            .unwrap();
        assert_eq!(dims.len(), 3);
        assert_eq!(dims[0], 1);
        assert_eq!(count, dims[1] * dims[2]);
    }
    assert!(!loaded());
}
