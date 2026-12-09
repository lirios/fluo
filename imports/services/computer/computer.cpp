// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

#include "computer.h"
#include "login1backend.h"
#include "upowerbackend.h"

#include <QDBusServiceWatcher>

using namespace Qt::StringLiterals;

namespace {

QString actionName(PowerAction action)
{
    switch (action) {
    case PowerAction::PowerOff:
        return u"PowerOff"_s;
    case PowerAction::Reboot:
        return u"Reboot"_s;
    case PowerAction::Suspend:
        return u"Suspend"_s;
    case PowerAction::Hibernate:
        return u"Hibernate"_s;
    case PowerAction::HybridSleep:
        return u"HybridSleep"_s;
    }
    return {};
}

} // namespace

Computer::Computer(QObject *parent)
    : QObject(parent)
    , m_bus(QDBusConnection::systemBus())
    , m_login1(new Login1Backend(m_bus, this))
    , m_upower(new UPowerBackend(m_bus, this))
{
    connect(m_login1, &Login1Backend::availableChanged, this,
            &Computer::login1AvailableChanged);
    connect(m_login1, &Login1Backend::canChanged, this, [this](PowerAction action) {
        switch (action) {
        case PowerAction::PowerOff:
            Q_EMIT canPowerOffChanged();
            break;
        case PowerAction::Reboot:
            Q_EMIT canRebootChanged();
            break;
        case PowerAction::Suspend:
            Q_EMIT canSuspendChanged();
            break;
        case PowerAction::Hibernate:
            Q_EMIT canHibernateChanged();
            break;
        case PowerAction::HybridSleep:
            Q_EMIT canHybridSleepChanged();
            break;
        }
    });
    connect(m_login1, &Login1Backend::failed, this,
            [this](PowerAction action, const QString &name, const QString &message) {
                Q_EMIT requestFailed(actionName(action), name, message);
            });

    connect(m_upower, &UPowerBackend::availableChanged, this,
            &Computer::upowerAvailableChanged);
    connect(m_upower, &UPowerBackend::onBatteryChanged, this, &Computer::powerSourceChanged);
    connect(m_upower, &UPowerBackend::lidPresentChanged, this, &Computer::lidPresentChanged);
    connect(m_upower, &UPowerBackend::lidClosedChanged, this, &Computer::lidClosedChanged);

    // Reload when a daemon is restarted, forget it when it goes away
    auto *watcher = new QDBusServiceWatcher(this);
    watcher->setConnection(m_bus);
    watcher->setWatchMode(QDBusServiceWatcher::WatchForOwnerChange);
    watcher->setWatchedServices({u"org.freedesktop.login1"_s, u"org.freedesktop.UPower"_s});
    connect(watcher, &QDBusServiceWatcher::serviceOwnerChanged, this,
            [this](const QString &service, const QString &, const QString &newOwner) {
                const bool login1 = service == "org.freedesktop.login1"_L1;
                if (newOwner.isEmpty()) {
                    if (login1)
                        m_login1->reset();
                    else
                        m_upower->reset();
                } else {
                    if (login1)
                        m_login1->refresh();
                    else
                        m_upower->refresh();
                }
            });
}

bool Computer::isLogin1Available() const
{
    return m_login1->isAvailable();
}

bool Computer::isUPowerAvailable() const
{
    return m_upower->isAvailable();
}

bool Computer::canPowerOff() const
{
    return m_login1->can(PowerAction::PowerOff);
}

bool Computer::canReboot() const
{
    return m_login1->can(PowerAction::Reboot);
}

bool Computer::canSuspend() const
{
    return m_login1->can(PowerAction::Suspend);
}

bool Computer::canHibernate() const
{
    return m_login1->can(PowerAction::Hibernate);
}

bool Computer::canHybridSleep() const
{
    return m_login1->can(PowerAction::HybridSleep);
}

Computer::PowerSource Computer::powerSource() const
{
    return m_upower->onBattery() ? BatteryPower : ACPower;
}

bool Computer::lidPresent() const
{
    return m_upower->lidPresent();
}

bool Computer::lidClosed() const
{
    return m_upower->lidClosed();
}

void Computer::powerOff()
{
    trigger(PowerAction::PowerOff);
}

void Computer::reboot()
{
    trigger(PowerAction::Reboot);
}

void Computer::suspend()
{
    trigger(PowerAction::Suspend);
}

void Computer::hibernate()
{
    trigger(PowerAction::Hibernate);
}

void Computer::hybridSleep()
{
    trigger(PowerAction::HybridSleep);
}

void Computer::refresh()
{
    m_login1->refresh();
    m_upower->refresh();
}

void Computer::trigger(PowerAction action)
{
    if (!m_login1->isAvailable()) {
        Q_EMIT requestFailed(actionName(action), u"org.freedesktop.DBus.Error.ServiceUnknown"_s,
                             u"systemd-logind is not available"_s);
        return;
    }
    m_login1->trigger(action);
}
