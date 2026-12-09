// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

#include "login1backend.h"

#include <QDBusMessage>
#include <QDBusPendingCallWatcher>
#include <QDBusPendingReply>
#include <QLoggingCategory>

#include <limits>

using namespace Qt::StringLiterals;

Q_STATIC_LOGGING_CATEGORY(lcLogin1, "fluo.services.computer.login1")

namespace {

const QString service = u"org.freedesktop.login1"_s;
const QString path = u"/org/freedesktop/login1"_s;
const QString managerInterface = u"org.freedesktop.login1.Manager"_s;

struct ActionInfo
{
    PowerAction action;
    QLatin1StringView method;
    QLatin1StringView query;
};

constexpr ActionInfo actions[] = {
    {PowerAction::PowerOff, "PowerOff"_L1, "CanPowerOff"_L1},
    {PowerAction::Reboot, "Reboot"_L1, "CanReboot"_L1},
    {PowerAction::Suspend, "Suspend"_L1, "CanSuspend"_L1},
    {PowerAction::Hibernate, "Hibernate"_L1, "CanHibernate"_L1},
    {PowerAction::HybridSleep, "HybridSleep"_L1, "CanHybridSleep"_L1},
};

const ActionInfo &info(PowerAction action)
{
    return actions[static_cast<int>(action)];
}

} // namespace

Login1Backend::Login1Backend(const QDBusConnection &bus, QObject *parent)
    : QObject(parent)
    , m_bus(bus)
{
    refresh();
}

bool Login1Backend::isAvailable() const
{
    return m_available;
}

bool Login1Backend::can(PowerAction action) const
{
    return m_can[static_cast<int>(action)];
}

void Login1Backend::refresh()
{
    for (const ActionInfo &entry : actions) {
        auto message = QDBusMessage::createMethodCall(service, path, managerInterface,
                                                      QString(entry.query));
        auto *watcher = new QDBusPendingCallWatcher(m_bus.asyncCall(message), this);
        connect(watcher, &QDBusPendingCallWatcher::finished, this,
                [this, action = entry.action](QDBusPendingCallWatcher *finished) {
                    finished->deleteLater();
                    QDBusPendingReply<QString> reply = *finished;
                    if (!reply.isValid()) {
                        qCDebug(lcLogin1, "%s failed: %s", qPrintable(info(action).query),
                                qPrintable(reply.error().message()));
                        setCan(action, false);
                        return;
                    }
                    setAvailable(true);
                    // "challenge" means the user has to authenticate first
                    const QString answer = reply.value();
                    setCan(action, answer == "yes"_L1 || answer == "challenge"_L1);
                });
    }
}

void Login1Backend::trigger(PowerAction action)
{
    auto message = QDBusMessage::createMethodCall(service, path, managerInterface,
                                                  QString(info(action).method));
    // Ask polkit to prompt instead of failing
    message << true;
    message.setInteractiveAuthorizationAllowed(true);

    // INT_MAX means no timeout, the user may take a while to authenticate
    auto *watcher = new QDBusPendingCallWatcher(
        m_bus.asyncCall(message, std::numeric_limits<int>::max()), this);
    connect(watcher, &QDBusPendingCallWatcher::finished, this,
            [this, action](QDBusPendingCallWatcher *finished) {
                finished->deleteLater();
                QDBusPendingReply<> reply = *finished;
                if (reply.isError()) {
                    qCWarning(lcLogin1, "%s failed: %s", qPrintable(info(action).method),
                              qPrintable(reply.error().message()));
                    Q_EMIT failed(action, reply.error().name(), reply.error().message());
                }
            });
}

void Login1Backend::reset()
{
    for (const ActionInfo &entry : actions)
        setCan(entry.action, false);
    setAvailable(false);
}

void Login1Backend::setAvailable(bool available)
{
    if (m_available == available)
        return;
    m_available = available;
    Q_EMIT availableChanged();
}

void Login1Backend::setCan(PowerAction action, bool can)
{
    bool &current = m_can[static_cast<int>(action)];
    if (current == can)
        return;
    current = can;
    Q_EMIT canChanged(action);
}
