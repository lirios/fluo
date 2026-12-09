// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

#pragma once

#include "powertypes.h"

#include <QDBusConnection>
#include <QObject>
#include <QtQmlIntegration>

class Login1Backend;
class UPowerBackend;

// What this device can do and the state of its power supply. Capabilities and
// actions come from systemd-logind (login1), power source and lid from UPower.
// A missing backend is not an error: its capabilities are false.
class Computer : public QObject
{
    Q_OBJECT
    QML_ELEMENT
    QML_SINGLETON

    Q_PROPERTY(bool login1Available READ isLogin1Available NOTIFY login1AvailableChanged FINAL)
    Q_PROPERTY(bool upowerAvailable READ isUPowerAvailable NOTIFY upowerAvailableChanged FINAL)

    // True when the action is allowed, possibly after authenticating
    Q_PROPERTY(bool canPowerOff READ canPowerOff NOTIFY canPowerOffChanged FINAL)
    Q_PROPERTY(bool canReboot READ canReboot NOTIFY canRebootChanged FINAL)
    Q_PROPERTY(bool canSuspend READ canSuspend NOTIFY canSuspendChanged FINAL)
    Q_PROPERTY(bool canHibernate READ canHibernate NOTIFY canHibernateChanged FINAL)
    Q_PROPERTY(bool canHybridSleep READ canHybridSleep NOTIFY canHybridSleepChanged FINAL)

    Q_PROPERTY(PowerSource powerSource READ powerSource NOTIFY powerSourceChanged FINAL)
    Q_PROPERTY(bool lidPresent READ lidPresent NOTIFY lidPresentChanged FINAL)
    Q_PROPERTY(bool lidClosed READ lidClosed NOTIFY lidClosedChanged FINAL)

public:
    enum PowerSource {
        ACPower = 0,
        BatteryPower,
    };
    Q_ENUM(PowerSource)

    explicit Computer(QObject *parent = nullptr);

    bool isLogin1Available() const;
    bool isUPowerAvailable() const;

    bool canPowerOff() const;
    bool canReboot() const;
    bool canSuspend() const;
    bool canHibernate() const;
    bool canHybridSleep() const;

    PowerSource powerSource() const;
    bool lidPresent() const;
    bool lidClosed() const;

    // Each emits requestFailed() if the action is refused or fails
    Q_INVOKABLE void powerOff();
    Q_INVOKABLE void reboot();
    Q_INVOKABLE void suspend();
    Q_INVOKABLE void hibernate();
    Q_INVOKABLE void hybridSleep();

    // Ask the backends again, e.g. after the system policy changed
    Q_INVOKABLE void refresh();

Q_SIGNALS:
    void login1AvailableChanged();
    void upowerAvailableChanged();
    void canPowerOffChanged();
    void canRebootChanged();
    void canSuspendChanged();
    void canHibernateChanged();
    void canHybridSleepChanged();
    void powerSourceChanged();
    void lidPresentChanged();
    void lidClosedChanged();
    // action is the method name: PowerOff, Reboot, Suspend, Hibernate or HybridSleep
    void requestFailed(const QString &action, const QString &errorName,
                       const QString &errorMessage);

private:
    void trigger(PowerAction action);

    QDBusConnection m_bus;
    Login1Backend *m_login1;
    UPowerBackend *m_upower;
};
