// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

#include "upowerbackend.h"

#include <QDBusMessage>
#include <QDBusPendingCallWatcher>
#include <QDBusPendingReply>
#include <QLoggingCategory>

using namespace Qt::StringLiterals;

Q_STATIC_LOGGING_CATEGORY(lcUPower, "fluo.services.computer.upower")

namespace {

const QString service = u"org.freedesktop.UPower"_s;
const QString path = u"/org/freedesktop/UPower"_s;
const QString interface = u"org.freedesktop.UPower"_s;
const QString propertiesInterface = u"org.freedesktop.DBus.Properties"_s;

} // namespace

UPowerBackend::UPowerBackend(const QDBusConnection &bus, QObject *parent)
    : QObject(parent)
    , m_bus(bus)
{
    m_bus.connect(service, path, propertiesInterface, u"PropertiesChanged"_s, this,
                  SLOT(handlePropertiesChanged(QString, QVariantMap, QStringList)));
    refresh();
}

bool UPowerBackend::isAvailable() const
{
    return m_available;
}

bool UPowerBackend::onBattery() const
{
    return m_onBattery;
}

bool UPowerBackend::lidPresent() const
{
    return m_lidPresent;
}

bool UPowerBackend::lidClosed() const
{
    return m_lidClosed;
}

void UPowerBackend::refresh()
{
    auto message = QDBusMessage::createMethodCall(service, path, propertiesInterface, u"GetAll"_s);
    message << interface;
    auto *watcher = new QDBusPendingCallWatcher(m_bus.asyncCall(message), this);
    connect(watcher, &QDBusPendingCallWatcher::finished, this,
            [this](QDBusPendingCallWatcher *finished) {
                finished->deleteLater();
                QDBusPendingReply<QVariantMap> reply = *finished;
                if (!reply.isValid()) {
                    qCDebug(lcUPower, "GetAll failed: %s", qPrintable(reply.error().message()));
                    return;
                }
                setAvailable(true);
                apply(reply.value());
            });
}

void UPowerBackend::reset()
{
    apply({{u"OnBattery"_s, false}, {u"LidIsPresent"_s, false}, {u"LidIsClosed"_s, false}});
    setAvailable(false);
}

void UPowerBackend::handlePropertiesChanged(const QString &changedInterface,
                                            const QVariantMap &changed, const QStringList &)
{
    if (changedInterface == interface)
        apply(changed);
}

void UPowerBackend::apply(const QVariantMap &properties)
{
    if (auto it = properties.constFind(u"OnBattery"_s); it != properties.constEnd()) {
        if (m_onBattery != it->toBool()) {
            m_onBattery = it->toBool();
            Q_EMIT onBatteryChanged();
        }
    }
    if (auto it = properties.constFind(u"LidIsPresent"_s); it != properties.constEnd()) {
        if (m_lidPresent != it->toBool()) {
            m_lidPresent = it->toBool();
            Q_EMIT lidPresentChanged();
        }
    }
    if (auto it = properties.constFind(u"LidIsClosed"_s); it != properties.constEnd()) {
        if (m_lidClosed != it->toBool()) {
            m_lidClosed = it->toBool();
            Q_EMIT lidClosedChanged();
        }
    }
}

void UPowerBackend::setAvailable(bool available)
{
    if (m_available == available)
        return;
    m_available = available;
    Q_EMIT availableChanged();
}
