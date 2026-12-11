// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

#pragma once

#include <QDBusConnection>
#include <QDBusUnixFileDescriptor>
#include <QObject>
#include <QTimer>
#include <QtQmlIntegration>

class QDBusServiceWatcher;

// The shell's side of the session: logging out and starting applications
// through fluo-session, and locking with logind.
//
// The logind part follows the login session named by XDG_SESSION_ID. A
// nested session has none, and then nothing comes from logind.
class Session : public QObject
{
    Q_OBJECT
    QML_ELEMENT
    QML_SINGLETON

    // Whether fluo-session runs, and takes logout and launch requests
    Q_PROPERTY(bool canLogout READ canLogout NOTIFY canLogoutChanged FINAL)
    Q_PROPERTY(bool canLaunch READ canLaunch NOTIFY canLaunchChanged FINAL)

    // Whether the login session was found in logind
    Q_PROPERTY(bool loginAvailable READ isLoginAvailable NOTIFY loginAvailableChanged FINAL)
    // Whether the screen is locked, for logind and its clients; the lock
    // screen sets it once the compositor confirms the lock
    Q_PROPERTY(bool lockedHint READ lockedHint WRITE setLockedHint NOTIFY lockedHintChanged FINAL)

public:
    explicit Session(QObject *parent = nullptr);

    bool canLogout() const;
    bool canLaunch() const;
    bool isLoginAvailable() const;
    bool lockedHint() const;
    void setLockedHint(bool locked);

    Q_INVOKABLE void logout();
    // appId is a desktop file ID, with or without ".desktop"
    Q_INVOKABLE void launchApplication(const QString &appId, const QStringList &uris = {});
    Q_INVOKABLE void launchAction(const QString &appId, const QString &actionId);

Q_SIGNALS:
    void canLogoutChanged();
    void canLaunchChanged();
    void loginAvailableChanged();
    void lockedHintChanged();

    // From logind, as asked by loginctl or ScreenSaver.Lock, and before the
    // system sleeps
    void lockRequested();
    // From logind, which checks with polkit who may ask
    void unlockRequested();

    void launchFailed(const QString &appId, const QString &message);

private Q_SLOTS:
    void handleLock();
    void handleUnlock();
    void handlePrepareForSleep(bool start);

private:
    void setCanLogout(bool value);
    void setCanLaunch(bool value);
    void checkService(const QString &name);
    void resolveLoginSession(const QString &id);
    void sendLockedHint();
    void takeSleepInhibitor();
    void releaseSleepInhibitor();
    void callLauncher(const QString &method, const QString &appId, const QVariantList &arguments);

    QDBusConnection m_sessionBus;
    QDBusConnection m_systemBus;
    QDBusServiceWatcher *m_watcher;
    bool m_canLogout = false;
    bool m_canLaunch = false;

    QString m_sessionPath;
    bool m_lockedHint = false;
    // Delays sleep until the screen is locked
    QDBusUnixFileDescriptor m_sleepInhibitor;
    bool m_preparingForSleep = false;
    QTimer m_sleepTimeout;
};
