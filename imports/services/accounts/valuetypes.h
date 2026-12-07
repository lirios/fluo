// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

#pragma once

#include <QDateTime>
#include <QObject>
#include <QString>
#include <QtQmlIntegration>

// One login session from the history of a user
struct LoginHistoryEntry
{
    Q_GADGET
    QML_VALUE_TYPE(loginHistoryEntry)

    Q_PROPERTY(QDateTime loginTime MEMBER loginTime FINAL)
    // Invalid while the session is still open
    Q_PROPERTY(QDateTime logoutTime MEMBER logoutTime FINAL)
    // Terminal or display of the session, such as "tty2" or ":0"
    Q_PROPERTY(QString type MEMBER type FINAL)

public:
    QDateTime loginTime;
    QDateTime logoutTime;
    QString type;

    bool operator==(const LoginHistoryEntry &other) const = default;
};

// Password and account expiration. Day counts are -1 and dates are invalid
// when they are not set.
struct ExpirationPolicy
{
    Q_GADGET
    QML_VALUE_TYPE(expirationPolicy)

    // False until the policy has been received
    Q_PROPERTY(bool valid MEMBER valid FINAL)
    Q_PROPERTY(QDateTime accountExpiration MEMBER accountExpiration FINAL)
    Q_PROPERTY(QDateTime lastPasswordChange MEMBER lastPasswordChange FINAL)
    Q_PROPERTY(qint64 minDaysBetweenChanges MEMBER minDaysBetweenChanges FINAL)
    Q_PROPERTY(qint64 maxDaysBetweenChanges MEMBER maxDaysBetweenChanges FINAL)
    Q_PROPERTY(qint64 daysToWarn MEMBER daysToWarn FINAL)
    Q_PROPERTY(qint64 daysAfterExpirationUntilLock MEMBER daysAfterExpirationUntilLock FINAL)

public:
    bool valid = false;
    QDateTime accountExpiration;
    QDateTime lastPasswordChange;
    qint64 minDaysBetweenChanges = -1;
    qint64 maxDaysBetweenChanges = -1;
    qint64 daysToWarn = -1;
    qint64 daysAfterExpirationUntilLock = -1;

    bool operator==(const ExpirationPolicy &other) const = default;
};
