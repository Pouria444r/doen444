use std::os::windows::ffi::OsStrExt;
use std::ptr::{null, null_mut};
use windows_sys::{
    core::GUID,
    Win32::{Foundation::HANDLE, NetworkManagement::WindowsFilteringPlatform::*},
};

pub struct Reservation(HANDLE);
impl Drop for Reservation {
    fn drop(&mut self) {
        unsafe {
            FwpmEngineClose0(self.0);
        }
    }
}
impl Reservation {
    pub fn begin(adapter: crate::network::Adapter) -> Result<Self, String> {
        adapter.validate().map_err(|e| e.to_string())?;
        let path = std::env::current_exe().map_err(|_| "Unknown application path")?;
        let path = path
            .as_os_str()
            .encode_wide()
            .chain([0])
            .collect::<Vec<_>>();
        let mut name = crate::wide("doen444 temporary network reservation");
        let display = FWPM_DISPLAY_DATA0 {
            name: name.as_mut_ptr(),
            description: null_mut(),
        };
        let session = FWPM_SESSION0 {
            flags: FWPM_SESSION_FLAG_DYNAMIC,
            displayData: display,
            txnWaitTimeoutInMSec: 3000,
            ..Default::default()
        };
        unsafe {
            let mut handle = null_mut();
            if FwpmEngineOpen0(null(), 10, null(), &session, &mut handle) != 0 {
                return Err("Windows denied network reservation".into());
            }
            let guard = Self(handle);
            let mut app = null_mut();
            if FwpmGetAppIdFromFileName0(path.as_ptr(), &mut app) != 0 {
                return Err("Cannot identify doen444".into());
            }
            let result = guard.install(adapter.luid, app, display);
            FwpmFreeMemory0((&mut app as *mut *mut FWP_BYTE_BLOB).cast());
            result?;
            Ok(guard)
        }
    }
    unsafe fn install(
        &self,
        mut luid: u64,
        app: *mut FWP_BYTE_BLOB,
        display: FWPM_DISPLAY_DATA0,
    ) -> Result<(), String> {
        let sublayer = FWPM_SUBLAYER0 {
            subLayerKey: GUID::from_u128(0xa6c11026_91e7_4128_b7cd_8ef83c231248),
            displayData: display,
            weight: 0x100,
            ..Default::default()
        };
        let mut conditions = [
            FWPM_FILTER_CONDITION0 {
                fieldKey: FWPM_CONDITION_IP_LOCAL_INTERFACE,
                matchType: FWP_MATCH_EQUAL,
                conditionValue: FWP_CONDITION_VALUE0 {
                    r#type: FWP_UINT64,
                    Anonymous: FWP_CONDITION_VALUE0_0 { uint64: &mut luid },
                },
            },
            FWPM_FILTER_CONDITION0 {
                fieldKey: FWPM_CONDITION_ALE_APP_ID,
                matchType: FWP_MATCH_NOT_EQUAL,
                conditionValue: FWP_CONDITION_VALUE0 {
                    r#type: FWP_BYTE_BLOB_TYPE,
                    Anonymous: FWP_CONDITION_VALUE0_0 { byteBlob: app },
                },
            },
        ];
        let error = "Windows denied exclusive mode. Turn Reserve off to continue.";
        if FwpmTransactionBegin0(self.0, 0) != 0 {
            return Err(error.into());
        }
        if FwpmSubLayerAdd0(self.0, &sublayer, null_mut()) != 0 {
            FwpmTransactionAbort0(self.0);
            return Err(error.into());
        }
        for layer in [
            FWPM_LAYER_ALE_AUTH_CONNECT_V4,
            FWPM_LAYER_ALE_AUTH_CONNECT_V6,
            FWPM_LAYER_ALE_AUTH_RECV_ACCEPT_V4,
            FWPM_LAYER_ALE_AUTH_RECV_ACCEPT_V6,
        ] {
            let mut filter = FWPM_FILTER0 {
                layerKey: layer,
                subLayerKey: sublayer.subLayerKey,
                displayData: display,
                numFilterConditions: conditions.len() as u32,
                filterCondition: conditions.as_mut_ptr(),
                ..Default::default()
            };
            filter.action.r#type = FWP_ACTION_BLOCK;
            if FwpmFilterAdd0(self.0, &filter, null_mut(), null_mut()) != 0 {
                FwpmTransactionAbort0(self.0);
                return Err(error.into());
            }
        }
        if FwpmTransactionCommit0(self.0) != 0 {
            return Err(error.into());
        }
        Ok(())
    }
}
