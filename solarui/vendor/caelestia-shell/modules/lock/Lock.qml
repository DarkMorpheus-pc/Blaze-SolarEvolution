pragma ComponentBehavior: Bound

import QtQuick
import Quickshell
import Quickshell.Io
import Quickshell.Wayland
import Caelestia.Services
import qs.services

Scope {
    Component.onCompleted: {
        if (!NiriService.isNiri)
            Hypr.extras.batchRequest(["j/getoption misc:allow_session_lock_restore", "j/locked"], (allowRestore, locked) => {
                if (allowRestore.bool && locked.locked)
                    SessionManager.lockRequested();
            });
    }

    Process {
        id: lockedHintProc
    }

    WlSessionLock {
        id: lock

        signal unlock

        onSecureChanged: {
            SessionManager.locked = secure;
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

    Connections {
        function onLockRequested(): void {
            lock.locked = true;
            Qt.callLater(() => SessionManager.locked = lock.locked);
        }

        function onUnlockRequested(): void {
            if (lock.locked)
                lock.unlock();
        }

        target: SessionManager
    }

    IpcHandler {
        function lock(): void {
            SessionManager.lockRequested();
        }

        function unlock(): void {
            SessionManager.unlockRequested();
        }

        function isLocked(): bool {
            return SessionManager.locked;
        }

        target: "lock"
    }
}
