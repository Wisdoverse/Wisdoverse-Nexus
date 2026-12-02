from array import array
import unittest

from qp1_room_load import (
    ROOMS, WRITE_RATE, HttpResults, Subscriber, Workload, http_report, payload,
)


class Qp1AccountingTest(unittest.IsolatedAsyncioTestCase):
    async def test_expired_slots_keep_the_full_planned_denominator(self):
        workload = Workload(None, "", "synthetic-secret", warmup=1, duration=1)
        workload.clock = lambda: 10.0
        await workload.schedule("write", WRITE_RATE, None)
        report = http_report([workload.phases["measurement"]["write"]])
        self.assertEqual(report["planned"], WRITE_RATE)
        self.assertEqual(report["outcomes"], {"expired_before_attempt": WRITE_RATE})
        self.assertEqual(report["not_attempted"], WRITE_RATE)
        self.assertEqual(report["planned_success_fraction"], 0)

    async def test_http_success_after_scheduled_deadline_keeps_both_denominators(self):
        result = HttpResults(4, late_launches=1)
        result.outcomes.update(success=1, timeout=1, unexpected_status=1, in_flight_limit=1)
        result.delays.extend([0.75, 0, 0])
        result.latencies.append(1.5)
        result.scheduled_latencies.append(2.25)
        result.statuses.update({200: 1, 503: 1})
        report = http_report([result])
        self.assertEqual(report["attempted"], 3)
        self.assertEqual(report["good_within_2s_of_attempt"], 1)
        self.assertEqual(report["good_within_2s_of_schedule"], 0)
        self.assertEqual(report["launched_after_next_slot"], 1)
        self.assertEqual(report["successful_http_latency"]["p99_ms"], 1500)
        self.assertEqual(report["status_counts"][503], 1)

    async def test_subscriber_delivery_partitions_include_unconfirmed_writes(self):
        workload = Workload(None, "", "synthetic-secret", warmup=1, duration=2)
        workload.start = 100
        sub = Subscriber(0, 0, None, array("d", [0]) * (workload.writes // ROOMS), [None] * (workload.writes // ROOMS))
        workload.subscribers.append(sub)
        sub.duplicates = 1
        for offset in range(6):
            index = WRITE_RATE + ROOMS * offset
            sent = workload.start + index / WRITE_RATE
            workload.sent_at[index] = sent
            if offset != 1 and offset != 5:
                workload.ack_ids[index] = f"ack-{index}"
            if offset < 4:
                sub.arrivals[index // ROOMS] = sent + (3 if offset == 2 else 1)
                sub.message_ids[index // ROOMS] = f"ack-{index}" if offset != 3 else "wrong-id"
        result = workload.deliveries()["subscribers"]["0/0"]
        self.assertEqual(result["planned_deliveries"], 10)
        self.assertEqual(result["received_by_schedule_deadline"], 2)
        self.assertEqual(result["received_after_schedule_deadline"], 1)
        self.assertEqual(result["received_without_http_ack"], 1)
        self.assertEqual(result["ack_id_mismatch"], 1)
        self.assertEqual(result["missing_confirmed_write"], 1)
        self.assertEqual(result["missing_unconfirmed_write"], 1)
        self.assertEqual(result["write_not_attempted"], 4)
        self.assertEqual(result["duplicate_frames"], 1)

    def test_payload_has_exactly_one_kib_and_unique_content(self):
        self.assertEqual(len(payload(105000).encode("utf-8")), 1024)
        self.assertNotEqual(payload(1), payload(2))
