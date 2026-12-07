// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

#pragma once

#include "valuetypes.h"

#include <QDateTime>
#include <QDBusConnection>
#include <QList>
#include <QObject>
#include <QStringList>
#include <QUrl>
#include <QVariantMap>
#include <QtQmlIntegration>

// One org.freedesktop.Accounts.User object. Properties are read-only: use the
// setters, which update them once the daemon confirms the change and emit
// requestFailed() otherwise.
class UserAccount : public QObject
{
    Q_OBJECT
    QML_ELEMENT
    QML_UNCREATABLE("Get user accounts from the Accounts singleton")

    // False until the properties have been received
    Q_PROPERTY(bool loaded READ isLoaded NOTIFY loadedChanged FINAL)
    Q_PROPERTY(QString userName READ userName NOTIFY userNameChanged FINAL)
    Q_PROPERTY(QString realName READ realName NOTIFY realNameChanged FINAL)
    Q_PROPERTY(QString homeDirectory READ homeDirectory NOTIFY homeDirectoryChanged FINAL)
    Q_PROPERTY(QString shell READ shell NOTIFY shellChanged FINAL)
    Q_PROPERTY(QString email READ email NOTIFY emailChanged FINAL)
    Q_PROPERTY(QString language READ language NOTIFY languageChanged FINAL)
    Q_PROPERTY(QStringList languages READ languages NOTIFY languagesChanged FINAL)
    Q_PROPERTY(QString session READ session NOTIFY sessionChanged FINAL)
    Q_PROPERTY(QString sessionType READ sessionType NOTIFY sessionTypeChanged FINAL)
    Q_PROPERTY(QString xSession READ xSession NOTIFY xSessionChanged FINAL)
    Q_PROPERTY(QString location READ location NOTIFY locationChanged FINAL)
    Q_PROPERTY(qint64 loginFrequency READ loginFrequency NOTIFY loginFrequencyChanged FINAL)
    Q_PROPERTY(QString iconFile READ iconFile NOTIFY iconFileChanged FINAL)
    Q_PROPERTY(bool saved READ saved NOTIFY savedChanged FINAL)
    Q_PROPERTY(bool locked READ locked NOTIFY lockedChanged FINAL)
    Q_PROPERTY(QString passwordHint READ passwordHint NOTIFY passwordHintChanged FINAL)
    Q_PROPERTY(bool automaticLogin READ automaticLogin NOTIFY automaticLoginChanged FINAL)
    Q_PROPERTY(bool systemAccount READ systemAccount NOTIFY systemAccountChanged FINAL)
    Q_PROPERTY(bool localAccount READ localAccount NOTIFY localAccountChanged FINAL)
    Q_PROPERTY(bool usesHomed READ usesHomed NOTIFY usesHomedChanged FINAL)
    Q_PROPERTY(qint64 userId READ userId NOTIFY userIdChanged FINAL)
    Q_PROPERTY(AccountType accountType READ accountType NOTIFY accountTypeChanged FINAL)
    Q_PROPERTY(PasswordMode passwordMode READ passwordMode NOTIFY passwordModeChanged FINAL)
    Q_PROPERTY(QDateTime loginTime READ loginTime NOTIFY loginTimeChanged FINAL)
    Q_PROPERTY(QString displayName READ displayName NOTIFY displayNameChanged FINAL)
    Q_PROPERTY(QUrl iconSource READ iconSource NOTIFY iconSourceChanged FINAL)
    // Oldest session first
    Q_PROPERTY(QList<LoginHistoryEntry> loginHistory READ loginHistory NOTIFY loginHistoryChanged FINAL)
    // Empty until loadExpirationPolicy() is called
    Q_PROPERTY(ExpirationPolicy expirationPolicy READ expirationPolicy NOTIFY expirationPolicyChanged FINAL)

public:
    enum AccountType { Standard = 0, Administrator = 1 };
    Q_ENUM(AccountType)

    enum PasswordMode { Regular = 0, SetAtLogin = 1, NoPassword = 2 };
    Q_ENUM(PasswordMode)

    UserAccount(const QDBusConnection &bus, const QString &path, QObject *parent = nullptr);

    bool isLoaded() const;
    QList<LoginHistoryEntry> loginHistory() const;
    ExpirationPolicy expirationPolicy() const;
    QString userName() const;
    QString realName() const;
    QString homeDirectory() const;
    QString shell() const;
    QString email() const;
    QString language() const;
    QStringList languages() const;
    QString session() const;
    QString sessionType() const;
    QString xSession() const;
    QString location() const;
    qint64 loginFrequency() const;
    QString iconFile() const;
    bool saved() const;
    bool locked() const;
    QString passwordHint() const;
    bool automaticLogin() const;
    bool systemAccount() const;
    bool localAccount() const;
    bool usesHomed() const;
    qint64 userId() const;
    AccountType accountType() const;
    PasswordMode passwordMode() const;
    QDateTime loginTime() const;
    QString displayName() const;
    QUrl iconSource() const;

    Q_INVOKABLE void setUserName(const QString &userName);
    Q_INVOKABLE void setRealName(const QString &realName);
    Q_INVOKABLE void setEmail(const QString &email);
    Q_INVOKABLE void setLanguage(const QString &language);
    Q_INVOKABLE void setLanguages(const QStringList &languages);
    Q_INVOKABLE void setSession(const QString &session);
    Q_INVOKABLE void setSessionType(const QString &sessionType);
    Q_INVOKABLE void setXSession(const QString &xSession);
    Q_INVOKABLE void setLocation(const QString &location);
    Q_INVOKABLE void setHomeDirectory(const QString &homeDirectory);
    Q_INVOKABLE void setShell(const QString &shell);
    Q_INVOKABLE void setIconFile(const QString &fileName);
    Q_INVOKABLE void setLocked(bool locked);
    Q_INVOKABLE void setAccountType(AccountType accountType);
    Q_INVOKABLE void setPasswordMode(PasswordMode mode);
    Q_INVOKABLE void setPasswordHint(const QString &hint);
    Q_INVOKABLE void setAutomaticLogin(bool enabled);
    // The password is hashed locally, the daemon never receives it in clear
    Q_INVOKABLE void setPassword(const QString &password, const QString &hint = QString());

    // Not read automatically, because it requires authorization
    Q_INVOKABLE void loadExpirationPolicy();

    // The daemon does not announce expiration changes, call
    // loadExpirationPolicy() to read them again. A negative number of days
    // removes that limit.
    Q_INVOKABLE void setPasswordExpirationPolicy(qint64 minDaysBetweenChanges,
                                                 qint64 maxDaysBetweenChanges, qint64 daysToWarn,
                                                 qint64 daysAfterExpirationUntilLock);
    // An invalid date means that the account never expires
    Q_INVOKABLE void setAccountExpiration(const QDateTime &expiration);

    void refresh();

Q_SIGNALS:
    void loadedChanged();
    void loginHistoryChanged();
    void expirationPolicyChanged();
    void userNameChanged();
    void realNameChanged();
    void homeDirectoryChanged();
    void shellChanged();
    void emailChanged();
    void languageChanged();
    void languagesChanged();
    void sessionChanged();
    void sessionTypeChanged();
    void xSessionChanged();
    void locationChanged();
    void loginFrequencyChanged();
    void iconFileChanged();
    void savedChanged();
    void lockedChanged();
    void passwordHintChanged();
    void automaticLoginChanged();
    void systemAccountChanged();
    void localAccountChanged();
    void usesHomedChanged();
    void userIdChanged();
    void accountTypeChanged();
    void passwordModeChanged();
    void loginTimeChanged();
    void displayNameChanged();
    void iconSourceChanged();
    void requestFailed(const QString &method, const QString &errorName, const QString &errorMessage);

private Q_SLOTS:
    void handleChanged();

private:
    void apply(QVariantMap properties);
    void invoke(const QString &method, const QVariantList &arguments);
    QUrl findIconSource() const;

    QDBusConnection m_bus;
    QString m_path;
    QVariantMap m_properties;
    QUrl m_iconSource;
    QList<LoginHistoryEntry> m_loginHistory;
    ExpirationPolicy m_expirationPolicy;
    bool m_loaded = false;
};
