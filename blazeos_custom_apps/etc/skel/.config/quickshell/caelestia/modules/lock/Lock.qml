pragma ComponentBehavior: Bound

import QtQuick
import Quickshell
import Quickshell.Io
import Quickshell.Wayland

Scope {
    property alias lock: lock

    Process {
        id: lockedHintProc
    }

    WlSessionLock {
        id: lock

        signal unlock

        onSecureChanged: {
            lockedHintProc.exec([
                "busctl",
                "--system",
                "call",
                "org.freedesktop.login1",
                "/org/freedesktop/login1/session/auto",
                "org.freedesktop.login1.Session",
                "SetLockedHint",
                "b",
                lock.secure ? "true" : "false"
            ]);
        }

        LockSurface {
            lock: lock
            pam: pam
        }
    }

    Pam {
        id: pam

        lock: lock
    }

    IpcHandler {
        function lock(): void {
            lock.locked = true;
        }

        function unlock(): void {
            lock.unlock();
        }

        function isLocked(): bool {
            return lock.locked || lock.secure;
        }

        target: "lock"
    }
}
