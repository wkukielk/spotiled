#!/bin/sh

connect() {
    (echo status; sleep 2; echo status) | websocat -k wss://localhost:5432 >/dev/null 2>&1
    return $?
}

test_two_clients() {
    connect &
    pid_former=$!
    sleep 1
    connect; status_later=$?
    wait $pid_former
    status_former=$?
    [ "$status_former" -ne 0 ] && [ "$status_later" -eq 0 ]
}

connect; one_client_err=$?
if connect; then status="OK"; else status="FAIL"; fi
echo "one client:  $status"

test_two_clients; preempt_client=$?
connect; one_client_err=$?
if connect; then status="OK"; else status="FAIL"; fi
echo "two clients:  $status"
