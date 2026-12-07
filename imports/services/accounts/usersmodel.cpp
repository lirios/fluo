// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

#include "usersmodel.h"

int UsersModel::count() const
{
    return m_users.size();
}

int UsersModel::rowCount(const QModelIndex &parent) const
{
    return parent.isValid() ? 0 : count();
}

QVariant UsersModel::data(const QModelIndex &index, int role) const
{
    if (!checkIndex(index, CheckIndexOption::IndexIsValid) || role != UserRole)
        return QVariant();
    return QVariant::fromValue(m_users.at(index.row()));
}

QHash<int, QByteArray> UsersModel::roleNames() const
{
    return {{UserRole, "user"}};
}

UserAccount *UsersModel::get(int row) const
{
    return m_users.value(row);
}

void UsersModel::add(UserAccount *user)
{
    if (m_users.contains(user))
        return;

    beginInsertRows(QModelIndex(), count(), count());
    m_users.append(user);
    endInsertRows();
    Q_EMIT countChanged();
}

void UsersModel::remove(UserAccount *user)
{
    const int row = m_users.indexOf(user);
    if (row < 0)
        return;

    beginRemoveRows(QModelIndex(), row, row);
    m_users.removeAt(row);
    endRemoveRows();
    Q_EMIT countChanged();
}

QList<UserAccount *> UsersModel::users() const
{
    return m_users;
}
