use serde::{Deserialize, Serialize};

use crate::NodeResponse;

/// Node extended information from /info REST API endpoint
#[derive(Serialize, Deserialize, PartialEq, Eq, Debug, Clone)]
#[repr(C)]
pub struct NodeInfo {
    /// Node name
    pub name: String,
    /// Ergo node app version
    #[serde(rename = "appVersion")]
    pub app_version: String,
}

impl NodeInfo {
    /// Returns true iff the ergo node is at least v4.0.100. This is due to the EIP-37 hard-fork.
    pub fn is_at_least_version_4_0_100(&self) -> bool {
        // Compare numbers, not text: as text "4.0.46" is greater than "4.0.100"
        let numbers: Result<Vec<u32>, _> = self
            .app_version
            .trim_start_matches('v')
            .split(['.', '-'])
            .take(3)
            .map(str::parse)
            .collect();
        match numbers {
            Ok(numbers) => numbers >= vec![4, 0, 100],
            // Builds without a version number, e.g. "HEAD-1a2b3c4d-SNAPSHOT"
            Err(_) => self.app_version.as_str() >= "4.0.100",
        }
    }
}

impl NodeResponse for NodeInfo {}

#[cfg(test)]
mod tests {
    use super::*;

    fn is_at_least_4_0_100(app_version: &str) -> bool {
        NodeInfo {
            name: "node".to_string(),
            app_version: app_version.to_string(),
        }
        .is_at_least_version_4_0_100()
    }

    #[test]
    fn compares_version_components_as_numbers() {
        for older in ["3.3.6", "4.0.8", "4.0.16.1", "4.0.46", "v4.0.46"] {
            assert!(!is_at_least_4_0_100(older), "{older}");
        }
        for newer in ["4.0.100", "4.0.105", "5.0.27", "6.0.9", "10.0.0"] {
            assert!(is_at_least_4_0_100(newer), "{newer}");
        }
    }

    #[test]
    fn accepts_development_builds() {
        for build in [
            "6.0.9-1a2b3c4d-SNAPSHOT",
            "v6.0.9-1a2b3c4d-SNAPSHOT",
            "HEAD-1a2b3c4d-SNAPSHOT",
        ] {
            assert!(is_at_least_4_0_100(build), "{build}");
        }
    }
}
